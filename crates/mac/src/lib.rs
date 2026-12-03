//! macOS helpers shared by the Soroi Desktop apps.
//!
//! Each helper runs a tool that ships with macOS (`open`, `osascript`, `pbcopy`, `pbpaste`),
//! so the apps need no extra framework bindings for these jobs. The crate builds on every
//! system, which keeps the tests running on Linux; the apps call it only on macOS.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Runs a command and returns its stdout. The error holds stderr, or the exit status.
pub fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{cmd}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if msg.is_empty() { format!("{cmd} failed with {}", out.status) } else { msg })
    }
}

/// Opens a file, a folder or a URL with its default app.
pub fn open(target: &str) -> Result<(), String> {
    spawn("open", &[target])
}

/// Opens a file with the named app, e.g. `open_with("Terminal", "/Users/me")`.
pub fn open_with(app: &str, target: &str) -> Result<(), String> {
    spawn("open", &["-a", app, target])
}

/// Shows a file or folder selected in a Finder window.
pub fn reveal(path: &Path) -> Result<(), String> {
    spawn("open", &["-R", &path.to_string_lossy()])
}

/// Starts a command and does not wait for it.
pub fn spawn(cmd: &str, args: &[&str]) -> Result<(), String> {
    Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{cmd}: {e}"))
}

/// Moves a file or folder to the Trash through Finder, so "Put Back" works.
pub fn trash(path: &Path) -> Result<(), String> {
    let p = applescript_string(&path.to_string_lossy());
    osascript(&format!("tell application \"Finder\" to delete (POSIX file {p} as alias)")).map(|_| ())
}

/// Runs AppleScript and returns its result as text.
pub fn osascript(script: &str) -> Result<String, String> {
    run("osascript", &["-e", script]).map(|s| s.trim_end().to_string())
}

/// Runs a shell command as root. macOS asks for the password in its own dialog.
pub fn admin_shell(command: &str) -> Result<String, String> {
    let c = applescript_string(command);
    osascript(&format!("do shell script {c} with administrator privileges"))
}

/// Shows a notification in Notification Center.
pub fn notify(title: &str, body: &str) {
    let script = format!("display notification {} with title {}", applescript_string(body), applescript_string(title));
    let _ = spawn("osascript", &["-e", &script]);
}

/// Puts text on the clipboard.
pub fn copy_text(text: &str) -> Result<(), String> {
    let mut child = Command::new("pbcopy").stdin(Stdio::piped()).spawn().map_err(|e| format!("pbcopy: {e}"))?;
    child.stdin.take().ok_or("pbcopy: no stdin")?.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    Ok(())
}

/// The text on the clipboard, if there is any.
pub fn paste_text() -> Option<String> {
    run("pbpaste", &[]).ok().filter(|s| !s.is_empty())
}

/// Puts a PNG file on the clipboard as an image, so other apps paste the picture.
pub fn copy_png_file(path: &Path) -> Result<(), String> {
    let p = applescript_string(&path.to_string_lossy());
    osascript(&format!("set the clipboard to (read (POSIX file {p}) as «class PNGf»)")).map(|_| ())
}

/// Puts a file on the clipboard, so Finder and chat apps paste the file itself.
pub fn copy_file(path: &Path) -> Result<(), String> {
    let p = applescript_string(&path.to_string_lossy());
    osascript(&format!("set the clipboard to (POSIX file {p})")).map(|_| ())
}

/// Puts PNG bytes on the clipboard as an image.
pub fn copy_png(bytes: &[u8]) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("soroi-clip-{}.png", std::process::id()));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let r = copy_png_file(&path);
    let _ = std::fs::remove_file(&path);
    r
}

/// Sets the desktop picture on every screen.
pub fn set_wallpaper(path: &Path) -> Result<(), String> {
    let p = applescript_string(&path.to_string_lossy());
    osascript(&format!("tell application \"System Events\" to tell every desktop to set picture to {p}")).map(|_| ())
}

/// The plist of a LaunchAgent that starts `args` at login and keeps it running.
pub fn launch_agent_plist(label: &str, args: &[&str]) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let items: String = args.iter().map(|a| format!("    <string>{}</string>\n", esc(a))).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{}</string>\n  \
         <key>ProgramArguments</key>\n  <array>\n{items}  </array>\n  <key>RunAtLoad</key>\n  <true/>\n  \
         <key>KeepAlive</key>\n  <dict>\n    <key>SuccessfulExit</key>\n    <false/>\n  </dict>\n\
         </dict>\n</plist>\n",
        esc(label)
    )
}

/// `~/Library/LaunchAgents/<label>.plist`.
pub fn launch_agent_path(label: &str) -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join("Library/LaunchAgents").join(format!("{label}.plist")))
}

/// Writes a LaunchAgent for `args` and starts it now. It also starts at every login.
pub fn install_launch_agent(label: &str, args: &[&str]) -> Result<(), String> {
    let path = launch_agent_path(label).ok_or("HOME is not set")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, launch_agent_plist(label, args)).map_err(|e| e.to_string())?;
    let domain = format!("gui/{}", uid());
    let p = path.to_string_lossy();
    // bootout fails when the agent is not loaded yet; that is fine.
    let _ = run("launchctl", &["bootout", &domain, &p]);
    run("launchctl", &["bootstrap", &domain, &p]).map(|_| ())
}

/// Stops a LaunchAgent and removes its plist.
pub fn remove_launch_agent(label: &str) -> Result<(), String> {
    let path = launch_agent_path(label).ok_or("HOME is not set")?;
    let _ = run("launchctl", &["bootout", &format!("gui/{}", uid()), &path.to_string_lossy()]);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// True when the LaunchAgent's plist exists.
pub fn has_launch_agent(label: &str) -> bool {
    launch_agent_path(label).is_some_and(|p| p.is_file())
}

fn uid() -> String {
    run("id", &["-u"]).map(|s| s.trim().to_string()).unwrap_or_else(|_| "501".into())
}

/// An AppleScript string literal with its quotes.
pub fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A shell word in single quotes, safe for `sh -c`.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Reads a key from `defaults`, e.g. `defaults_read("-g", "AppleInterfaceStyle")`.
pub fn defaults_read(domain: &str, key: &str) -> Option<String> {
    run("defaults", &["read", domain, key]).ok().map(|s| s.trim().to_string())
}

/// Writes a key with `defaults write <domain> <key> -<kind> <value>`; `kind` is `bool`, `int`, `float` or `string`.
pub fn defaults_write(domain: &str, key: &str, kind: &str, value: &str) -> Result<(), String> {
    run("defaults", &["write", domain, key, &format!("-{kind}"), value]).map(|_| ())
}

/// The apps in `/Applications`, `/System/Applications` and `~/Applications`, as `.app` bundle paths.
pub fn app_bundles() -> Vec<std::path::PathBuf> {
    let mut roots = vec![
        std::path::PathBuf::from("/Applications"),
        std::path::PathBuf::from("/Applications/Utilities"),
        std::path::PathBuf::from("/System/Applications"),
        std::path::PathBuf::from("/System/Applications/Utilities"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(Path::new(&home).join("Applications"));
    }
    let mut out = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "app") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_applescript() {
        assert_eq!(applescript_string(r#"a "b" \c"#), r#""a \"b\" \\c""#);
    }

    #[test]
    fn writes_launch_agent() {
        let p = launch_agent_plist("dev.soroi.x", &["/opt/x", "--daemon", "a&b"]);
        assert!(p.contains("<string>dev.soroi.x</string>"));
        assert!(p.contains("<string>--daemon</string>"));
        assert!(p.contains("<string>a&amp;b</string>"));
    }

    #[test]
    fn quotes_shell() {
        assert_eq!(sh_quote("it's"), r#"'it'\''s'"#);
    }
}
