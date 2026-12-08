//! Shortcuts that other apps add to Beacon with `*.shortcuts` files. A package installs the file and
//! removes it with the app. The format is in README.md, "Add shortcuts from your app".

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;

use crate::features::apps::{desktop, exec};
use crate::items::{Accent, Action, Item, Run, Visual};
use crate::platform::spawn;
use crate::search::rank;
use crate::theme::parts::Icon;

pub const KIND: &str = "Shortcut";
/// A Suggest command that runs longer is stopped. Its lines so far still count.
const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_CHOICES: usize = 500;
const SHOWN_ALL: usize = 50;
const SHOWN_MATCHES: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shortcut {
    /// `<file name without .shortcuts>:<group id>`.
    pub id: String,
    pub name: String,
    pub comment: String,
    pub keywords: Vec<String>,
    pub icon: String,
    pub exec: Vec<String>,
    /// The program that must be installed. Default: the first word of Exec.
    pub try_exec: String,
    /// Lower case, without the space that follows them.
    pub prefixes: Vec<String>,
    /// The title of an item with an argument. `%s` is the argument.
    pub title: String,
    pub suggest: Vec<String>,
    pub free_text: bool,
    pub confirm: Option<(String, String, String)>,
}

/// One line of a Suggest command's output.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub value: String,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
}

/// The items of a shortcut whose prefix the query starts with.
pub struct Prefixed {
    pub title: String,
    /// The id of the shortcut's own item, which the results then leave out.
    pub root: String,
    pub items: Vec<Item>,
}

pub struct Shortcuts {
    list: Vec<Shortcut>,
    choices: Arc<Mutex<HashMap<String, Vec<Choice>>>>,
    started: HashSet<String>,
    fresh: Arc<AtomicBool>,
    ctx: Option<egui::Context>,
}

impl Shortcuts {
    pub fn load() -> Shortcuts {
        Shortcuts::new(scan(&dirs()))
    }

    pub fn new(list: Vec<Shortcut>) -> Shortcuts {
        Shortcuts { list, choices: Arc::default(), started: HashSet::new(), fresh: Arc::default(), ctx: None }
    }

    /// Lets a finished Suggest command wake the window.
    pub fn set_ctx(&mut self, ctx: egui::Context) {
        self.ctx = Some(ctx);
    }

    /// One item per shortcut, for the root list and the search.
    pub fn items(&self) -> Vec<Item> {
        let mut out: Vec<Item> = self.list.iter().map(root_item).collect();
        out.sort_by_key(|i| i.title.to_lowercase());
        out
    }

    /// True once after a Suggest command has finished, so the list is built again.
    pub fn take_fresh(&self) -> bool {
        self.fresh.swap(false, Ordering::Relaxed)
    }

    /// Sections for a query that starts with a prefix, like "update fire". Empty for other queries.
    pub fn sections(&mut self, query: &str) -> Vec<Prefixed> {
        let mut out = Vec::new();
        for i in 0..self.list.len() {
            let Some(arg) = argument(query, &self.list[i].prefixes) else { continue };
            let sc = self.list[i].clone();
            let choices = if sc.suggest.is_empty() { Some(Vec::new()) } else { self.choices(&sc) };
            out.push(Prefixed {
                title: sc.name.clone(),
                root: root_id(&sc),
                items: arg_items(&sc, arg, choices.as_deref()),
            });
        }
        out
    }

    /// The choices of a Suggest command. The first call starts it in the background and gives None.
    fn choices(&mut self, sc: &Shortcut) -> Option<Vec<Choice>> {
        if let Some(c) = self.choices.lock().ok()?.get(&sc.id) {
            return Some(c.clone());
        }
        if self.started.insert(sc.id.clone()) {
            let (id, argv, store, fresh) =
                (sc.id.clone(), sc.suggest.clone(), self.choices.clone(), self.fresh.clone());
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let c = suggest(&argv);
                if let Ok(mut s) = store.lock() {
                    s.insert(id, c);
                }
                fresh.store(true, Ordering::Relaxed);
                if let Some(ctx) = ctx {
                    ctx.request_repaint();
                }
            });
        }
        None
    }
}

/// The user folder first, so a file there replaces a system file with the same name.
/// Homebrew does not add its share folder to XDG_DATA_DIRS, so its folders are added.
pub fn dirs() -> Vec<PathBuf> {
    let data =
        std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
    let mut all: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
    all.extend(data.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    all.extend(["/opt/homebrew/share", "/usr/local/share", "/home/linuxbrew/.linuxbrew/share"].map(PathBuf::from));
    let mut out: Vec<PathBuf> = Vec::new();
    for d in all.into_iter().map(|d| d.join("beacon/shortcuts")) {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// Every shortcut whose program is installed, so a file left behind by a removed app shows nothing.
/// Reads only small files, so it runs before the window opens.
pub fn scan(dirs: &[PathBuf]) -> Vec<Shortcut> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> =
            rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "shortcuts")).collect();
        files.sort();
        for path in files {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(String::from) else { continue };
            if !seen.insert(stem.clone()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            out.extend(parse(&stem, &text).into_iter().filter(|s| spawn::which(&s.try_exec).is_some()));
        }
    }
    out
}

/// The shortcuts of one file, sorted by group id. Groups without Name or Exec are skipped.
pub fn parse(stem: &str, text: &str) -> Vec<Shortcut> {
    let groups = desktop::groups(text);
    let mut out: Vec<Shortcut> = groups
        .iter()
        .filter_map(|(head, g)| {
            let id = head.strip_prefix("Shortcut ")?.trim();
            let get = |k: &str| g.get(k).map(|v| v.trim().to_string()).unwrap_or_default();
            let (name, exec) = (get("Name"), exec::split(&get("Exec")));
            if id.is_empty() || name.is_empty() || exec.is_empty() {
                return None;
            }
            let suggest = exec::split(&get("Suggest"));
            let confirm = Some(get("Confirm")).filter(|c| !c.is_empty()).map(|q| {
                let verb = Some(get("ConfirmButton")).filter(|v| !v.is_empty()).unwrap_or_else(|| name.clone());
                (q, get("ConfirmBody"), verb)
            });
            Some(Shortcut {
                id: format!("{stem}:{id}"),
                title: Some(get("Title"))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| format!("{name} \u{201c}%s\u{201d}")),
                name,
                comment: get("Comment"),
                keywords: desktop::list(&get("Keywords")).map(String::from).collect(),
                icon: get("Icon"),
                try_exec: Some(get("TryExec")).filter(|t| !t.is_empty()).unwrap_or_else(|| exec[0].clone()),
                exec,
                prefixes: desktop::list(&get("Prefix")).map(str::to_lowercase).collect(),
                free_text: get("FreeText") == "true" || suggest.is_empty(),
                suggest,
                confirm,
            })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The text after a prefix and a space, like "fire" in "update fire". Empty for "update " alone.
pub fn argument<'a>(query: &'a str, prefixes: &[String]) -> Option<&'a str> {
    let q = query.trim_start();
    let lower = q.to_lowercase();
    prefixes
        .iter()
        .find(|p| lower.starts_with(p.as_str()) && lower[p.len()..].starts_with(' '))
        .map(|p| q[p.len()..].trim())
}

/// Replaces `%s` with the argument and `%%` with `%` in each word of Exec.
pub fn expand(exec: &[String], arg: &str) -> Vec<String> {
    exec.iter().map(|w| fill(w, arg)).collect()
}

fn fill(text: &str, arg: &str) -> String {
    let mut out = String::with_capacity(text.len() + arg.len());
    let mut it = text.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('s') => out.push_str(arg),
            Some('%') => out.push('%'),
            Some(o) => {
                out.push('%');
                out.push(o);
            }
            None => out.push('%'),
        }
    }
    out
}

/// `value<TAB>title<TAB>subtitle<TAB>icon` per line. Only the value is needed.
pub fn parse_choices(text: &str) -> Vec<Choice> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split('\t').map(str::trim);
            let value = f.next().filter(|v| !v.is_empty())?.to_string();
            let mut next = || f.next().unwrap_or("").to_string();
            let title = Some(next()).filter(|t| !t.is_empty()).unwrap_or_else(|| value.clone());
            Some(Choice { value, title, subtitle: next(), icon: next() })
        })
        .take(MAX_CHOICES)
        .collect()
}

fn suggest(argv: &[String]) -> Vec<Choice> {
    let Some((prog, args)) = argv.split_first() else { return Vec::new() };
    let child = Command::new(prog).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return Vec::new() };
    let out = child.stdout.take();
    let child = Arc::new(Mutex::new(child));
    let watch = child.clone();
    // Kill does nothing once the child is reaped, so a reused pid is safe.
    std::thread::spawn(move || {
        std::thread::sleep(TIMEOUT);
        if let Ok(mut c) = watch.lock() {
            let _ = c.kill();
        }
    });
    let mut text = String::new();
    if let Some(mut o) = out {
        let _ = o.read_to_string(&mut text);
    }
    if let Ok(mut c) = child.lock() {
        let _ = c.wait();
    }
    parse_choices(&text)
}

fn visual(icon: &str) -> Visual {
    if icon.is_empty() { Visual::Glyph(Icon::Forward, Accent::Iris) } else { Visual::App(icon.to_string()) }
}

/// Exec gets the value. The confirm text gets the label people read, like "Notes" for "soroi-notes".
fn run(sc: &Shortcut, value: &str, label: &str) -> Run {
    let cmd = Run::Command(expand(&sc.exec, value));
    match &sc.confirm {
        Some((title, body, verb)) => {
            Run::Confirm { title: fill(title, label), body: fill(body, label), verb: verb.clone(), run: Box::new(cmd) }
        }
        None => cmd,
    }
}

fn root_id(sc: &Shortcut) -> String {
    format!("shortcut:{}", sc.id)
}

fn root_item(sc: &Shortcut) -> Item {
    let run = match sc.prefixes.first() {
        // Enter types the prefix, so the next key types the argument.
        Some(p) => Run::Fill(format!("{p} ")),
        None => run(sc, "", ""),
    };
    let mut keywords = sc.keywords.clone();
    keywords.extend(sc.prefixes.iter().cloned());
    Item {
        id: root_id(sc),
        title: sc.name.clone(),
        subtitle: sc.comment.clone(),
        keywords,
        visual: visual(&sc.icon),
        kind: KIND,
        actions: vec![Action::new(&sc.name, Icon::Forward, run).hint("Enter")],
    }
}

fn arg_item(sc: &Shortcut, value: &str, label: &str, subtitle: &str, icon: &str) -> Item {
    let title = fill(&sc.title, label);
    let mut actions = vec![Action::new(title.clone(), Icon::Forward, run(sc, value, label)).hint("Enter")];
    if value != label {
        actions.push(Action::new("Copy Value", Icon::Copy, Run::Copy(value.to_string())));
    }
    Item {
        id: format!("shortcut:{}:{value}", sc.id),
        title,
        subtitle: if subtitle.is_empty() { sc.comment.clone() } else { subtitle.to_string() },
        keywords: Vec::new(),
        visual: visual(if icon.is_empty() { &sc.icon } else { icon }),
        kind: KIND,
        actions,
    }
}

/// The items for one prefix shortcut. `choices` is None while the Suggest command still runs.
fn arg_items(sc: &Shortcut, arg: &str, choices: Option<&[Choice]>) -> Vec<Item> {
    let choices = choices.unwrap_or_default();
    let picked: Vec<&Choice> = if arg.is_empty() {
        choices.iter().take(SHOWN_ALL).collect()
    } else {
        let mut scored: Vec<(f32, &Choice)> = choices
            .iter()
            .filter_map(|c| {
                let probe = Item {
                    id: String::new(),
                    title: c.title.clone(),
                    subtitle: c.subtitle.clone(),
                    keywords: vec![c.value.clone()],
                    visual: Visual::Glyph(Icon::Forward, Accent::Iris),
                    kind: KIND,
                    actions: Vec::new(),
                };
                rank::score(arg, &probe).map(|s| (s, c))
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
        scored.into_iter().take(SHOWN_MATCHES).map(|(_, c)| c).collect()
    };
    let mut out: Vec<Item> = picked.iter().map(|c| arg_item(sc, &c.value, &c.title, &c.subtitle, &c.icon)).collect();
    let exact = picked.iter().any(|c| c.value.eq_ignore_ascii_case(arg) || c.title.eq_ignore_ascii_case(arg));
    if sc.free_text && !arg.is_empty() && !exact {
        out.push(arg_item(sc, arg, arg, "", ""));
    }
    out
}

/// A new folder with these files, for tests.
#[cfg(test)]
fn temp_dir(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("beacon-shortcuts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (f, t) in files {
        std::fs::write(dir.join(f), t).unwrap();
    }
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: &str = "\
# A comment
[Shortcut new]
Name=New Note
Comment=Soroi Notes
Keywords=page;write;
Icon=soroi-notes
Exec=sh --new

[Shortcut broken]
Name=No Exec
";

    const UPKEEP: &str = "\
[Shortcut update]
Name=Update an App
Title=Update %s
Prefix=update;Upgrade
Suggest=upkeep --apps
Exec=upkeep --update %s
Confirm=Update %s?
";

    #[test]
    fn files_are_parsed() {
        let n = parse("soroi-notes", NOTES);
        assert_eq!(n.len(), 1);
        let s = &n[0];
        assert_eq!(s.id, "soroi-notes:new");
        assert_eq!(s.keywords, ["page", "write"]);
        assert_eq!(s.exec, ["sh", "--new"]);
        assert!(s.prefixes.is_empty() && s.free_text && s.confirm.is_none());
        assert_eq!(s.title, "New Note \u{201c}%s\u{201d}");

        let u = &parse("upkeep", UPKEEP)[0];
        assert_eq!(u.prefixes, ["update", "upgrade"]);
        assert_eq!(u.suggest, ["upkeep", "--apps"]);
        assert!(!u.free_text);
        assert_eq!(u.confirm, Some(("Update %s?".into(), String::new(), "Update an App".into())));
    }

    #[test]
    fn the_argument_follows_a_prefix() {
        let p = vec!["update".to_string(), "upgrade".to_string()];
        assert_eq!(argument("update mailroom", &p), Some("mailroom"));
        assert_eq!(argument("Upgrade  Firefox ", &p), Some("Firefox"));
        assert_eq!(argument("update ", &p), Some(""));
        assert_eq!(argument("update", &p), None);
        assert_eq!(argument("updates x", &p), None);
        assert_eq!(argument("mailroom", &p), None);
    }

    #[test]
    fn exec_takes_the_argument() {
        let exec = vec!["uplink".to_string(), "--connect".into(), "%s".into(), "100%%".into(), "50%x".into()];
        assert_eq!(expand(&exec, "Home 5G"), ["uplink", "--connect", "Home 5G", "100%", "50%x"]);
    }

    #[test]
    fn choices_need_only_a_value() {
        let c = parse_choices("firefox\tFirefox\tfirefox, with Upkeep\tfirefox\n\nhome\n\t\tskipped\n");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].title, "Firefox");
        assert_eq!(c[0].icon, "firefox");
        assert_eq!(
            c[1],
            Choice { value: "home".into(), title: "home".into(), subtitle: String::new(), icon: String::new() }
        );
    }

    #[test]
    fn choices_are_ranked_and_free_text_is_added() {
        let mut sc = parse("upkeep", UPKEEP).remove(0);
        let choices = parse_choices("firefox\tFirefox\nmailroom\tMailroom\nsoroi-notes\tNotes\n");
        let titles = |items: Vec<Item>| items.into_iter().map(|i| i.title).collect::<Vec<_>>();
        assert_eq!(titles(arg_items(&sc, "", Some(&choices))), ["Update Firefox", "Update Mailroom", "Update Notes"]);
        assert_eq!(titles(arg_items(&sc, "mail", Some(&choices))), ["Update Mailroom"]);
        assert!(arg_items(&sc, "zzz", Some(&choices)).is_empty());
        sc.free_text = true;
        assert_eq!(titles(arg_items(&sc, "zzz", Some(&choices))), ["Update zzz"]);
        assert_eq!(titles(arg_items(&sc, "firefox", Some(&choices))), ["Update Firefox"]);
        let run = &arg_items(&sc, "notes", Some(&choices))[0].actions[0].run;
        match run {
            Run::Confirm { title, run, .. } => {
                assert_eq!(title, "Update Notes?");
                assert!(matches!(&**run, Run::Command(a) if a == &["upkeep", "--update", "soroi-notes"]));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn prefix_shortcuts_type_their_prefix() {
        let sc = parse("upkeep", UPKEEP).remove(0);
        let item = root_item(&sc);
        assert!(matches!(&item.actions[0].run, Run::Fill(q) if q == "update "));
        assert!(item.keywords.contains(&"update".to_string()));
    }

    #[test]
    fn the_user_folder_wins_and_missing_programs_hide() {
        let user = temp_dir("user", &[("notes.shortcuts", NOTES)]);
        let other = "[Shortcut x]\nName=Gone\nExec=no-such-program-here\n";
        let system = temp_dir(
            "system",
            &[("notes.shortcuts", "[Shortcut old]\nName=Old\nExec=sh\n"), ("gone.shortcuts", other), ("x.txt", NOTES)],
        );
        let all = scan(&[user.clone(), system.clone()]);
        assert_eq!(all.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["notes:new"]);
        let _ = std::fs::remove_dir_all(user);
        let _ = std::fs::remove_dir_all(system);
    }

    #[test]
    fn suggest_reads_the_output() {
        let c = suggest(&["printf".into(), "a\\tA\\nb\\n".into()]);
        assert_eq!(c.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["A", "b"]);
        assert!(suggest(&["no-such-program-here".into()]).is_empty());
    }
}
