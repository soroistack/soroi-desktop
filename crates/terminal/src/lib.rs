//! Finds the terminal the Soroi Desktop apps open on Linux and BSD. The order: the terminal picked in
//! Tailor (~/.config/xdg-terminals.list), $TERMINAL, xdg-terminal-exec, Tether, then other common terminals.
//! Also knows which installed programs need no terminal.

use std::path::{Path, PathBuf};

/// Shown when no terminal is installed at all.
pub const MISSING: &str = "No terminal found. Install Tether, or pick a terminal in Tailor > Apps.";

const KNOWN: [&str; 13] = [
    "tether",
    "kitty",
    "ghostty",
    "foot",
    "alacritty",
    "wezterm",
    "konsole",
    "gnome-terminal",
    "ptyxis",
    "kgx",
    "xfce4-terminal",
    "terminator",
    "xterm",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Terminal {
    pub program: String,
    /// Words that always follow the program, like `--single-instance` from $TERMINAL.
    pub args: Vec<String>,
    /// What the terminal wants before a command, like `-e`.
    pub flag: Vec<String>,
}

impl Terminal {
    /// The program name without its folder, like "kitty".
    pub fn name(&self) -> &str {
        Path::new(&self.program).file_name().and_then(|n| n.to_str()).unwrap_or(&self.program)
    }

    /// The terminal with no command: it starts the shell.
    pub fn open(&self) -> Vec<String> {
        std::iter::once(self.program.clone()).chain(self.args.iter().cloned()).collect()
    }

    /// The terminal running `argv`.
    pub fn run(&self, argv: &[String]) -> Vec<String> {
        let mut v = self.open();
        v.extend(self.flag.iter().cloned());
        v.extend(argv.iter().cloned());
        v
    }
}

/// The terminal to open. `None` when none is installed.
pub fn find() -> Option<Terminal> {
    let picked = dirs::config_dir().and_then(|c| std::fs::read_to_string(c.join("xdg-terminals.list")).ok());
    let picked = picked.iter().flat_map(|t| t.lines()).filter_map(desktop_exec);
    let env = std::env::var("TERMINAL").ok();
    let known = ["xdg-terminal-exec"].iter().chain(KNOWN.iter()).map(|t| t.to_string());
    picked.chain(env).chain(known).find_map(|t| parse(&t))
}

/// A terminal from a command line like "kitty --single-instance". `None` when its program is not installed.
pub fn parse(command: &str) -> Option<Terminal> {
    let mut words = command.split_whitespace().map(String::from);
    let program = words.next()?;
    if !installed(&program) {
        return None;
    }
    let flag = flag(Path::new(&program).file_name()?.to_str()?).iter().map(|f| f.to_string()).collect();
    Some(Terminal { program, args: words.collect(), flag })
}

fn flag(name: &str) -> &'static [&'static str] {
    match name {
        "kitty" | "foot" | "xdg-terminal-exec" => &[],
        "wezterm" => &["start", "--"],
        "gnome-terminal" | "ptyxis" | "kgx" => &["--"],
        "xfce4-terminal" | "terminator" => &["-x"],
        _ => &["-e"],
    }
}

/// The program of a line in xdg-terminals.list, like "kitty.desktop" or "kitty.desktop:new-window".
fn desktop_exec(line: &str) -> Option<String> {
    let id = line.trim().split(':').next()?;
    if id.is_empty() || id.starts_with('#') {
        return None;
    }
    let text = data_dirs().iter().find_map(|d| std::fs::read_to_string(d.join("applications").join(id)).ok())?;
    entry(&text)
        .find_map(|l| l.strip_prefix("Exec="))?
        .split_whitespace()
        .next()
        .map(|p| p.trim_matches('"').to_string())
}

/// The lines of a .desktop file's main group.
fn entry(text: &str) -> impl Iterator<Item = &str> {
    text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['))
}

/// True when `program` is an installed app with its own window, by its .desktop file.
pub fn has_window(program: &str) -> bool {
    let files =
        data_dirs().into_iter().filter_map(|d| std::fs::read_dir(d.join("applications")).ok()).flatten().flatten();
    let mut entries = files.map(|f| f.path()).filter(|p| p.extension().is_some_and(|x| x == "desktop"));
    installed(program) && entries.any(|p| std::fs::read_to_string(p).is_ok_and(|text| opens_window(&text, program)))
}

fn opens_window(text: &str, program: &str) -> bool {
    let Some(exec) = entry(text).find_map(|l| l.strip_prefix("Exec=")) else { return false };
    let mut words = exec.split_whitespace().map(|w| w.trim_matches('"'));
    let name = words.next().and_then(|p| Path::new(p).file_name());
    // An app started as `java -jar app.jar` does not make every java command a window.
    name.is_some_and(|n| n == program)
        && words.all(|w| w.starts_with('%'))
        && !entry(text).any(|l| l == "Terminal=true")
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeEditor {
    pub name: String,
    pub terminal: bool,
    exec: String,
}

impl CodeEditor {
    pub fn command(&self, quoted_folder: &str) -> String {
        let words = self.exec.split_whitespace().filter(|w| !matches!(*w, "%i" | "%c" | "%k"));
        let is_target = |w: &str| matches!(w, "%f" | "%F" | "%u" | "%U");
        let mut line: Vec<&str> = words.map(|w| if is_target(w) { quoted_folder } else { w }).collect();
        if !line.contains(&quoted_folder) {
            line.push(quoted_folder);
        }
        line.join(" ")
    }
}

pub fn default_code_editor() -> Option<CodeEditor> {
    ["text/x-python", "text/javascript", "text/plain"].iter().find_map(|kind| {
        let out = std::process::Command::new("xdg-mime").args(["query", "default", kind]).output().ok()?;
        let id = String::from_utf8(out.stdout).ok()?;
        let file = |d: PathBuf| std::fs::read_to_string(d.join("applications").join(id.trim())).ok();
        code_editor(&data_dirs().into_iter().find_map(file)?)
    })
}

fn code_editor(text: &str) -> Option<CodeEditor> {
    let value = |key: &str| entry(text).find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
    let takes_a_folder = value("Categories")?.split(';').any(|c| c == "Development");
    takes_a_folder.then_some(CodeEditor {
        name: value("Name")?.to_string(),
        terminal: value("Terminal") == Some("true"),
        exec: value("Exec")?.to_string(),
    })
}

fn data_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty());
    let system = system.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs::data_dir().into_iter().chain(std::env::split_paths(&system)).collect()
}

pub fn installed(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_get_the_flag_their_terminal_wants() {
        let t = |program: &str, flag: &[&str]| Terminal {
            program: program.into(),
            args: vec![],
            flag: flag.iter().map(|f| f.to_string()).collect(),
        };
        let htop = ["htop".to_string()];
        assert_eq!(t("/usr/bin/kitty", flag("kitty")).run(&htop), ["/usr/bin/kitty", "htop"]);
        assert_eq!(t("tether", flag("tether")).run(&htop), ["tether", "-e", "htop"]);
        assert_eq!(t("wezterm", flag("wezterm")).run(&htop), ["wezterm", "start", "--", "htop"]);
    }

    #[test]
    fn reads_the_program_of_a_picked_terminal() {
        let dir = std::env::temp_dir().join(format!("soroi-terminal-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("applications")).unwrap();
        let entry = "[Desktop Entry]\nName=Tether\nExec=tether\n\n[Desktop Action new-window]\nExec=tether --new\n";
        std::fs::write(dir.join("applications/tether.desktop"), entry).unwrap();
        // SAFETY: no other test in this crate reads XDG_DATA_DIRS.
        unsafe { std::env::set_var("XDG_DATA_DIRS", &dir) };
        assert_eq!(desktop_exec("tether.desktop:new-window").as_deref(), Some("tether"));
        assert_eq!(desktop_exec("# a comment"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opens_a_folder_in_the_code_editor() {
        let app = |exec: &str, categories: &str| {
            code_editor(&format!("[Desktop Entry]\nName=App\nExec={exec}\nCategories={categories}\n"))
        };
        let command = |exec| app(exec, "TextEditor;Development;IDE;").unwrap().command("'/my shop'");
        assert_eq!(command("/usr/bin/code %F"), "/usr/bin/code '/my shop'");
        assert_eq!(command("flatpak run dev.zed.Zed @@u %U @@"), "flatpak run dev.zed.Zed @@u '/my shop' @@");
        assert_eq!(command("idea"), "idea '/my shop'");
        assert_eq!(app("gnome-text-editor %U", "GNOME;GTK;Utility;TextEditor;"), None);
    }

    #[test]
    fn knows_the_apps_with_their_own_window() {
        let file = |lines: &str| format!("[Desktop Entry]\nType=Application\n{lines}\n");
        assert!(opens_window(&file("Exec=/usr/bin/twofold %f\nTerminal=false"), "twofold"));
        assert!(!opens_window(&file("Exec=twofold %f\nTerminal=false"), "cargo"));
        assert!(!opens_window(&file("Exec=htop\nTerminal=true"), "htop"));
        assert!(!opens_window(&file("Exec=java -jar app.jar\nTerminal=false"), "java"));
    }
}
