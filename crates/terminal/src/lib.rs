//! Finds the terminal the Soroi Desktop apps open on Linux and BSD. The order: the terminal picked in
//! Tailor (~/.config/xdg-terminals.list), $TERMINAL, xdg-terminal-exec, Tether, then other common terminals.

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
    let exec = text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
    exec.filter_map(|l| l.strip_prefix("Exec=")).next()?.split_whitespace().next().map(|p| p.trim_matches('"').to_string())
}

fn data_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty());
    let system = system.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs::data_dir().into_iter().chain(std::env::split_paths(&system)).collect()
}

fn installed(program: &str) -> bool {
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
}
