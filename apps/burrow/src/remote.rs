//! Phones and network shares through GVfs. `gio mount` mounts them, and the gvfsd-fuse bridge shows
//! each mount as a plain folder in /run/user/<uid>/gvfs, so the normal listing, copy and preview work.
//! Needs the gvfs package, plus gvfs-mtp for phones and gvfs-smb for Windows shares.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::fs::percent_decode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Phone,
    Share,
    /// Soroi Files over WebDAV, signed in from Settings.
    Soroi,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub label: String,
    pub kind: Kind,
    /// The GVfs location, e.g. smb://nas/photos/ or mtp://Google_Pixel_7_2A0B/.
    pub uri: String,
    /// The folder of the mount. None until it is mounted.
    pub path: Option<PathBuf>,
}

/// The command that installs what phones and shares need, shown when GVfs is missing.
pub fn install_command() -> &'static str {
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    install_for(&os)
}

fn install_for(os_release: &str) -> &'static str {
    let ids: String = os_release
        .lines()
        .filter_map(|l| l.strip_prefix("ID=").or_else(|| l.strip_prefix("ID_LIKE=")))
        .collect::<Vec<_>>()
        .join(" ");
    if ids.contains("debian") || ids.contains("ubuntu") {
        "sudo apt install gvfs-backends gvfs-fuse"
    } else if ids.contains("fedora") || ids.contains("rhel") {
        "sudo dnf install gvfs-mtp gvfs-smb gvfs-fuse"
    } else {
        // Arch ships the WebDAV backend, which Soroi Files needs, in gvfs-dnssd.
        "sudo pacman -S --asexplicit gvfs gvfs-mtp gvfs-smb gvfs-dnssd"
    }
}

pub fn fuse_root() -> PathBuf {
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    PathBuf::from(format!("/run/user/{uid}/gvfs"))
}

/// True when the GVfs daemon is installed. gvfsd starts on demand, so the binary is enough.
pub fn available() -> bool {
    ["/usr/lib/gvfsd", "/usr/libexec/gvfsd", "/usr/lib/gvfs/gvfsd"].iter().any(|p| Path::new(p).exists())
}

/// Mounted phones and shares, then attached phones that are not mounted yet. Slow-ish (one `gio` call): run it off the UI thread.
pub fn list() -> Vec<Remote> {
    let gio = Command::new("gio").args(["mount", "-li"]).stderr(Stdio::null()).output();
    let text = gio.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let listed = parse_gio_list(&text);
    let root = fuse_root();
    let mut out = Vec::new();
    let mut names: Vec<String> = std::fs::read_dir(&root)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    for name in names {
        let Some(mut r) = parse_fuse_name(&name) else { continue };
        if let Some(m) = listed.mounts.iter().find(|m| same_uri(&m.uri, &r.uri)) {
            r.label = m.name.clone();
        }
        r.path = Some(root.join(&name));
        out.push(r);
    }
    for v in listed.phones {
        if !out.iter().any(|r| same_uri(&r.uri, &v.uri)) {
            out.push(Remote { label: v.name, kind: Kind::Phone, uri: v.uri, path: None });
        }
    }
    out
}

pub fn same_uri(a: &str, b: &str) -> bool {
    a.trim_end_matches('/').eq_ignore_ascii_case(b.trim_end_matches('/'))
}

/// One folder name of the FUSE bridge, like `smb-share:server=nas,share=photos`, as a location.
pub fn parse_fuse_name(name: &str) -> Option<Remote> {
    let (kind, rest) = name.split_once(':')?;
    let mut keys = std::collections::HashMap::new();
    for pair in rest.split(',') {
        let (k, v) = pair.split_once('=')?;
        keys.insert(k, percent_decode(v));
    }
    let get = |k: &str| keys.get(k).cloned().unwrap_or_default();
    let host = get("host");
    let user = keys.get("user").map(|u| format!("{u}@")).unwrap_or_default();
    let port = keys.get("port").map(|p| format!(":{p}")).unwrap_or_default();
    let (label, kind, uri) = match kind {
        "smb-share" => {
            let (server, share) = (get("server"), get("share"));
            (format!("{share} on {server}"), Kind::Share, format!("smb://{user}{server}{port}/{share}/"))
        }
        "smb-server" => (get("server"), Kind::Share, format!("smb://{}/", get("server"))),
        "sftp" => (format!("{user}{host}"), Kind::Share, format!("sftp://{user}{host}{port}/")),
        "ftp" | "ftps" => (host.clone(), Kind::Share, format!("{kind}://{user}{host}{port}/")),
        "dav" | "davs" => {
            let scheme = if kind == "davs" || get("ssl") == "true" { "davs" } else { "dav" };
            let prefix = get("prefix");
            let prefix = prefix.trim_matches('/');
            let path = if prefix.is_empty() { String::new() } else { format!("{prefix}/") };
            (host.clone(), Kind::Share, format!("{scheme}://{user}{host}{port}/{path}"))
        }
        "afp-volume" => (get("volume"), Kind::Share, format!("afp://{host}/{}/", get("volume"))),
        "nfs" => (host.clone(), Kind::Share, format!("nfs://{host}{}", get("prefix"))),
        "mtp" | "gphoto2" => (host.replace('_', " "), Kind::Phone, format!("{kind}://{host}/")),
        _ => return None,
    };
    Some(Remote { label, kind, uri, path: None })
}

#[derive(Debug, Default, PartialEq)]
pub struct GioList {
    pub mounts: Vec<Named>,
    /// Attached phones and cameras, mounted or not.
    pub phones: Vec<Named>,
}

#[derive(Debug, PartialEq)]
pub struct Named {
    pub name: String,
    pub uri: String,
}

/// Reads `gio mount -li`. Mounts are `Mount(0): Pixel 7 -> mtp://Google_Pixel_7_2A0B/`. A volume is
/// `Volume(0): Pixel 7` with an indented `activation_root=mtp://…/` line.
pub fn parse_gio_list(text: &str) -> GioList {
    let mut out = GioList::default();
    let mut volume: Option<String> = None;
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = after_head(l, "Mount(") {
            volume = None;
            if let Some((name, uri)) = rest.split_once(" -> ") {
                out.mounts.push(Named { name: name.trim().into(), uri: uri.trim().into() });
            }
        } else if let Some(rest) = after_head(l, "Volume(") {
            volume = Some(rest.trim().to_string());
        } else if after_head(l, "Drive(").is_some() {
            volume = None;
        } else if let (Some(name), Some(uri)) = (&volume, l.strip_prefix("activation_root="))
            && (uri.starts_with("mtp://") || uri.starts_with("gphoto2://"))
        {
            out.phones.push(Named { name: name.clone(), uri: uri.into() });
        }
    }
    out
}

/// The text after `Mount(3): `.
fn after_head<'a>(line: &'a str, head: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(head)?;
    let (_, rest) = rest.split_once("):")?;
    Some(rest)
}

#[derive(Debug, PartialEq, Eq)]
pub enum MountError {
    /// The server asked for a user or password and none was given.
    NeedsLogin,
    WrongLogin,
    Failed(String),
}

impl MountError {
    pub fn text(&self) -> String {
        match self {
            MountError::NeedsLogin => "This server wants a user name and password.".into(),
            MountError::WrongLogin => "The user name or password is wrong.".into(),
            MountError::Failed(e) => e.clone(),
        }
    }
}

const TIMEOUT: Duration = Duration::from_secs(60);

/// Mounts a location and returns its folder. `login` answers the prompts of `gio mount`: user and
/// password. Without it the first prompt ends the try with NeedsLogin, so the caller can ask.
pub fn mount(uri: &str, login: Option<(&str, &str)>) -> Result<PathBuf, MountError> {
    let mut child = Command::new("gio")
        .args(["mount", uri])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| MountError::Failed(format!("Cannot run gio: {e}")))?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    // gio prints each prompt without a newline and waits for one line on stdin.
    let started = Instant::now();
    let mut seen = String::new();
    let mut passwords = 0;
    let mut buf = [0u8; 512];
    let mut result: Option<MountError> = None;
    loop {
        let n = match stdout.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        seen.push_str(&String::from_utf8_lossy(&buf[..n]));
        let Some(prompt) = pending_prompt(&seen) else { continue };
        let answer = match (prompt, login) {
            (_, None) => {
                result = Some(MountError::NeedsLogin);
                break;
            }
            (Prompt::Password, Some(_)) if passwords > 0 => {
                result = Some(MountError::WrongLogin);
                break;
            }
            (Prompt::Password, Some((_, pass))) => {
                passwords += 1;
                pass.to_string()
            }
            (Prompt::User, Some((user, _))) => user.to_string(),
            (Prompt::Anonymous, Some(_)) => "n".into(),
            (Prompt::Other, Some(_)) => String::new(),
        };
        seen.clear();
        if writeln!(stdin, "{answer}").is_err() {
            break;
        }
        if started.elapsed() > TIMEOUT {
            result = Some(MountError::Failed("The server did not answer in time.".into()));
            break;
        }
    }
    if result.is_some() {
        let _ = child.kill();
    }
    drop(stdin);
    let status = child.wait();
    let err = err_reader.join().unwrap_or_default();
    if let Some(e) = result {
        return Err(e);
    }
    let ok = status.is_ok_and(|s| s.success()) || err.contains("already mounted");
    if !ok {
        return Err(MountError::Failed(friendly(uri, &err)));
    }
    local_path(uri).ok_or_else(|| MountError::Failed("Mounted, but GVfs shows no folder for it. Is gvfsd-fuse running?".into()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prompt {
    User,
    Password,
    Anonymous,
    Other,
}

/// The prompt gio waits on, if the text so far ends in one: `User [kaarel]: `, `Password: `, `Domain [WORKGROUP]: `.
fn pending_prompt(text: &str) -> Option<Prompt> {
    let last = text.rsplit('\n').next()?;
    if !last.trim_end().ends_with(':') && !last.trim_end().ends_with("]:") && !last.trim_end().ends_with('?') {
        return None;
    }
    let l = last.to_lowercase();
    Some(if l.starts_with("password") {
        Prompt::Password
    } else if l.starts_with("user") {
        Prompt::User
    } else if l.contains("anonymous") {
        Prompt::Anonymous
    } else {
        Prompt::Other
    })
}

/// gio's errors start with `gio: smb://x/: ` and are written for programmers. Phones need a hint.
fn friendly(uri: &str, err: &str) -> String {
    let msg = err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let msg = msg.rsplit_once(": ").map_or(msg, |(_, m)| m).trim();
    if uri.starts_with("mtp://") || uri.starts_with("gphoto2://") {
        return format!("{msg}. Unlock the phone and choose File transfer in its USB notification.");
    }
    if (uri.starts_with("dav://") || uri.starts_with("davs://")) && msg.to_lowercase().contains("not supported") {
        return format!("{msg}. WebDAV needs the GVfs WebDAV backend: {}", install_command());
    }
    if msg.is_empty() { "The server did not let us in.".into() } else { msg.to_string() }
}

/// The folder of a mounted location, from `gio info`: `local path: /run/user/1000/gvfs/…`.
fn local_path(uri: &str) -> Option<PathBuf> {
    let out = Command::new("gio").args(["info", "-a", "standard::name", uri]).stderr(Stdio::null()).output().ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("local path: ").map(|p| PathBuf::from(p.trim())))
}

pub fn unmount(uri: &str) -> Result<(), String> {
    let out = Command::new("gio").args(["mount", "-u", uri]).output().map_err(|e| format!("Cannot run gio: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(friendly(uri, &String::from_utf8_lossy(&out.stderr)))
    }
}

/// What a person types, made into a location: `nas/photos` becomes `smb://nas/photos`.
pub fn normalize(address: &str) -> Option<String> {
    let a = address.trim();
    if a.is_empty() || a.contains(char::is_whitespace) {
        return None;
    }
    let a = a.strip_prefix("\\\\").map(|s| s.replace('\\', "/")).unwrap_or_else(|| a.to_string());
    if let Some((scheme, rest)) = a.split_once("://") {
        let known = ["smb", "sftp", "ssh", "ftp", "ftps", "dav", "davs", "afp", "nfs"];
        if !known.contains(&scheme) || rest.is_empty() {
            return None;
        }
        let scheme = if scheme == "ssh" { "sftp" } else { scheme };
        return Some(format!("{scheme}://{rest}"));
    }
    Some(format!("smb://{a}"))
}

/// The user in `sftp://me@host/`, if the address names one.
pub fn user_of(uri: &str) -> Option<String> {
    let rest = uri.split_once("://")?.1;
    let host = rest.split('/').next()?;
    let (user, _) = host.split_once('@')?;
    let user = user.split(';').next_back().unwrap_or(user);
    (!user.is_empty()).then(|| percent_decode(user))
}

/// A short name for a saved server address, for the sidebar.
pub fn label_of(uri: &str) -> String {
    let rest = uri.split_once("://").map_or(uri, |(_, r)| r).trim_end_matches('/');
    match rest.split_once('/') {
        Some((host, path)) => format!("{} on {host}", path.rsplit('/').next().unwrap_or(path)),
        None => rest.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuse_names() {
        let r = parse_fuse_name("smb-share:server=nas.local,share=photos").unwrap();
        assert_eq!((r.label.as_str(), r.kind, r.uri.as_str()), ("photos on nas.local", Kind::Share, "smb://nas.local/photos/"));
        let r = parse_fuse_name("sftp:host=example.com,port=2222,user=kaarel").unwrap();
        assert_eq!(r.uri, "sftp://kaarel@example.com:2222/");
        let r = parse_fuse_name("mtp:host=Google_Pixel_7_2A0B").unwrap();
        assert_eq!((r.label.as_str(), r.kind, r.uri.as_str()), ("Google Pixel 7 2A0B", Kind::Phone, "mtp://Google_Pixel_7_2A0B/"));
        let r = parse_fuse_name("dav:host=cloud.example.com,ssl=true,prefix=%2Fremote.php%2Fwebdav").unwrap();
        assert_eq!(r.uri, "davs://cloud.example.com/remote.php/webdav/");
        assert!(parse_fuse_name("weird").is_none());
    }

    #[test]
    fn gio_list() {
        let text = "Drive(0): Samsung SSD\n  Type: GProxyDrive (GProxyVolumeMonitorUDisks2)\n\
Volume(0): Pixel 7\n  Type: GProxyVolume (GProxyVolumeMonitorMTP)\n  ids:\n   unix-device: '/dev/bus/usb/003/012'\n  activation_root=mtp://Google_Pixel_7_2A0B/\n\
Mount(0): photos on nas.local -> smb://nas.local/photos/\n  Type: GDaemonMount\n";
        let l = parse_gio_list(text);
        assert_eq!(l.phones, vec![Named { name: "Pixel 7".into(), uri: "mtp://Google_Pixel_7_2A0B/".into() }]);
        assert_eq!(l.mounts, vec![Named { name: "photos on nas.local".into(), uri: "smb://nas.local/photos/".into() }]);
    }

    #[test]
    fn prompts() {
        assert_eq!(pending_prompt("Authentication Required\nEnter user and password for share “photos”:\nUser [kaarel]: "), Some(Prompt::User));
        assert_eq!(pending_prompt("Domain [WORKGROUP]: "), Some(Prompt::Other));
        assert_eq!(pending_prompt("Password: "), Some(Prompt::Password));
        assert_eq!(pending_prompt("Enter user and password\n"), None);
    }

    #[test]
    fn install_hint() {
        assert_eq!(install_for("ID=ubuntu\nID_LIKE=debian\n"), "sudo apt install gvfs-backends gvfs-fuse");
        assert_eq!(install_for("ID=arch\n"), "sudo pacman -S --asexplicit gvfs gvfs-mtp gvfs-smb gvfs-dnssd");
        assert_eq!(install_for("ID=fedora\n"), "sudo dnf install gvfs-mtp gvfs-smb gvfs-fuse");
    }

    #[test]
    fn addresses() {
        assert_eq!(normalize("nas/photos").as_deref(), Some("smb://nas/photos"));
        assert_eq!(normalize("\\\\nas\\photos").as_deref(), Some("smb://nas/photos"));
        assert_eq!(normalize("ssh://me@host/srv").as_deref(), Some("sftp://me@host/srv"));
        assert_eq!(normalize("http://x"), None);
        assert_eq!(normalize(""), None);
        assert_eq!(label_of("smb://nas/photos/"), "photos on nas");
        assert_eq!(label_of("sftp://me@host/"), "me@host");
        assert_eq!(user_of("sftp://me@host/srv").as_deref(), Some("me"));
        assert_eq!(user_of("smb://WORKGROUP;kaarel@nas/photos").as_deref(), Some("kaarel"));
        assert_eq!(user_of("smb://nas/photos"), None);
    }
}
