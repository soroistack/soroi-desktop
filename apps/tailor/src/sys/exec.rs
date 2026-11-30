//! Turns a desktop file's Exec key into one shell command for a Hyprland bind.

use std::path::Path;

use super::has;

/// The command that starts an app with no files. Apps that ask for a terminal get one.
pub fn command(exec: &str, name: &str, icon: &str, in_terminal: bool) -> String {
    let mut args = argv(exec, name, icon);
    if in_terminal && !args.is_empty() {
        args.splice(0..0, terminal());
    }
    args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
}

/// The program a shell command starts, without its folder.
pub fn program(command: &str) -> &str {
    let first = command.split_whitespace().next().unwrap_or("").trim_matches(['\'', '"']);
    first.rsplit('/').next().unwrap_or(first)
}

/// Splits an Exec value as the Desktop Entry spec says. Field codes for files expand to nothing.
fn argv(exec: &str, name: &str, icon: &str) -> Vec<String> {
    let mut out = Vec::new();
    for arg in split(&exec.replace("\\\\", "\\")) {
        match arg.as_str() {
            "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" | "%k" => {}
            "%i" if icon.is_empty() => {}
            "%i" => out.extend(["--icon".to_string(), icon.to_string()]),
            _ => out.push(expand(&arg, name)),
        }
    }
    out
}

fn expand(arg: &str, name: &str) -> String {
    let mut out = String::new();
    let mut it = arg.chars();
    while let Some(c) = it.next() {
        match c {
            '%' => match it.next() {
                Some('%') => out.push('%'),
                Some('c') => out.push_str(name),
                _ => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Splits on spaces outside double quotes. Inside quotes a backslash escapes `"`, `` ` ``, `$` and `\`.
fn split(exec: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut quoted = false;
    let mut it = exec.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.get_or_insert_default();
            }
            '\\' if quoted && it.peek().is_some_and(|n| matches!(n, '"' | '`' | '$' | '\\')) => {
                cur.get_or_insert_default().extend(it.next());
            }
            c if c.is_whitespace() && !quoted => out.extend(cur.take()),
            c => cur.get_or_insert_default().push(c),
        }
    }
    out.extend(cur);
    out
}

/// Quotes an argument for the shell when it needs it.
fn quote(arg: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c);
    if !arg.is_empty() && arg.chars().all(plain) { arg.to_string() } else { format!("'{}'", arg.replace('\'', "'\\''")) }
}

/// xdg-terminal-exec, then $TERMINAL, then a known terminal, each with the flag it needs before a command.
fn terminal() -> Vec<String> {
    if has("xdg-terminal-exec") {
        return vec!["xdg-terminal-exec".into()];
    }
    let known = ["kitty", "foot", "alacritty", "ghostty", "wezterm", "konsole", "gnome-terminal", "xterm"];
    let term = std::env::var("TERMINAL")
        .ok()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| known.iter().find(|t| has(t)).map(|t| t.to_string()))
        .unwrap_or_else(|| "xterm".into());
    let flags: &[&str] = match Path::new(&term).file_name().and_then(|n| n.to_str()) {
        Some("kitty" | "foot") => &[],
        Some("wezterm") => &["start", "--"],
        Some("gnome-terminal") => &["--"],
        _ => &["-e"],
    };
    std::iter::once(term.clone()).chain(flags.iter().map(|f| f.to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_shell_commands() {
        assert_eq!(command("firefox %u", "Firefox", "", false), "firefox");
        assert_eq!(command(r#""/opt/My App/run" --x %F"#, "", "", false), "'/opt/My App/run' --x");
        assert_eq!(command(r#"sh -c "echo \\$HOME it's""#, "", "", false), r#"sh -c 'echo $HOME it'\''s'"#);
        assert_eq!(command("app --name=%c 100%% %i", "My App", "ic", false), "app '--name=My App' 100% --icon ic");
        assert_eq!(command("flatpak run org.x @@u %U @@", "", "", false), "flatpak run org.x @@u @@");
        assert!(command("htop", "", "", true).ends_with(" htop"));
        assert_eq!(program("'/usr/bin/nautilus' -w"), "nautilus");
        assert_eq!(program(""), "");
    }
}
