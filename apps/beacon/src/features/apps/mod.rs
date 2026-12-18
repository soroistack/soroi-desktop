pub mod desktop;
pub mod exec;
pub mod icons;
pub mod mac;

use std::path::PathBuf;

use crate::items::{Action, Item, Run, Visual};
use crate::platform::spawn;
use crate::theme::parts::Icon;

pub use desktop::Entry;

#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub argv: Vec<String>,
    pub terminal: bool,
    pub dir: Option<PathBuf>,
}

pub fn launch(l: &Launch) -> Result<(), String> {
    let argv = if l.terminal { spawn::in_terminal(&l.argv)? } else { l.argv.clone() };
    spawn::detached(&argv, l.dir.as_deref(), &[])
}

fn launch_of(e: &Entry, exec: &str) -> Launch {
    Launch {
        argv: exec::argv(exec, &e.name, &e.icon, &e.path.to_string_lossy()),
        terminal: e.terminal,
        dir: e.dir.as_ref().map(PathBuf::from),
    }
}

pub fn items(entries: &[Entry]) -> Vec<Item> {
    entries.iter().map(item).collect()
}

fn item(e: &Entry) -> Item {
    let main = launch_of(e, &e.exec);
    let mut actions = vec![Action::new("Open", Icon::Open, Run::Launch(main.clone())).hint("Enter")];
    for a in &e.actions {
        actions.push(Action::new(a.name.clone(), Icon::Open, Run::Launch(launch_of(e, &a.exec))));
    }
    actions.push(Action::new("Copy Command", Icon::Copy, Run::Copy(main.argv.join(" "))));
    let path = e.path.to_string_lossy().into_owned();
    if cfg!(target_os = "macos") {
        actions.push(Action::new("Show in Finder", Icon::Folder, Run::Command(vec!["open".into(), "-R".into(), path])));
    } else {
        actions.push(Action::new("Open Desktop File", Icon::Folder, Run::Open(path)));
    }
    // On macOS every app starts with `open`, which says nothing about the app.
    let program = main.argv.first().filter(|_| !cfg!(target_os = "macos")).map(|p| p.rsplit('/').next().unwrap_or(p).to_string());
    let mut keywords = e.keywords.clone();
    keywords.extend([e.generic.clone(), e.id.clone()].into_iter().filter(|k| !k.is_empty()));
    keywords.extend(program);
    Item {
        id: format!("app:{}", e.id),
        title: e.name.clone(),
        subtitle: if e.generic.eq_ignore_ascii_case(&e.name) { String::new() } else { e.generic.clone() },
        keywords,
        visual: Visual::App(e.icon.clone()),
        kind: "Application",
        actions,
    }
}
