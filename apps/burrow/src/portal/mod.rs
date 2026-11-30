//! The file chooser portal. `burrow --portal` is a D-Bus service that xdg-desktop-portal calls when an app
//! asks for a file. It starts one `burrow --pick` window for each request.

pub mod install;
mod toolkits;

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use zbus::blocking::connection;
use zbus::blocking::fdo::DBusProxy;
use zbus::fdo::RequestNameFlags;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use crate::pick::filter::Filter;
use crate::pick::request::{Answer, Choice, Mode, Request};

pub const SERVE: &str = "--portal";
pub const PICK: &str = "--pick";
pub const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.burrow";
const PATH: &str = "/org/freedesktop/portal/desktop";

const DONE: u32 = 0;
const CANCELLED: u32 = 1;
const FAILED: u32 = 2;

type Options = HashMap<String, OwnedValue>;
type Results = HashMap<String, OwnedValue>;
/// A filter as D-Bus sends it: its name, then globs (0) and MIME types (1).
type WireFilter = (String, Vec<(u32, String)>);
type WireChoice = (String, String, Vec<(String, String)>, String);

pub fn serve() -> Result<(), String> {
    // A new build takes this path's place while the service runs, so the path is read now.
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let run = || -> zbus::Result<()> {
        let conn = connection::Builder::session()?.serve_at(PATH, Chooser { exe: exe.clone() })?.build()?;
        let lost = DBusProxy::new(&conn)?.receive_name_lost()?;
        let flags = RequestNameFlags::ReplaceExisting | RequestNameFlags::AllowReplacement | RequestNameFlags::DoNotQueue;
        conn.request_name_with_flags(BUS_NAME, flags)?;
        for l in lost {
            if l.args().is_ok_and(|a| a.name == BUS_NAME) {
                break;
            }
        }
        Ok(())
    };
    run().map_err(|e| format!("cannot serve the file chooser: {e}"))
}

struct Chooser {
    exe: PathBuf,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Chooser {
    #[allow(clippy::too_many_arguments)]
    async fn open_file(&self, handle: OwnedObjectPath, _app_id: String, parent_window: String, title: String, options: Options, #[zbus(object_server)] server: &zbus::ObjectServer) -> (u32, Results) {
        let mode = if flag(&options, "directory") { Mode::Folder } else { Mode::Open };
        self.pick(server, handle, mode, parent_window, title, options).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_file(&self, handle: OwnedObjectPath, _app_id: String, parent_window: String, title: String, options: Options, #[zbus(object_server)] server: &zbus::ObjectServer) -> (u32, Results) {
        self.pick(server, handle, Mode::Save, parent_window, title, options).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_files(&self, handle: OwnedObjectPath, _app_id: String, parent_window: String, title: String, options: Options, #[zbus(object_server)] server: &zbus::ObjectServer) -> (u32, Results) {
        self.pick(server, handle, Mode::SaveMany, parent_window, title, options).await
    }
}

impl Chooser {
    async fn pick(&self, server: &zbus::ObjectServer, handle: OwnedObjectPath, mode: Mode, parent: String, title: String, options: Options) -> (u32, Results) {
        let filters = wire_filters(&options);
        let req = request(mode, parent, title, &options, &filters);
        let window = Window::default();
        let path: ObjectPath<'_> = handle.into_inner();
        if let Err(e) = server.at(&path, Handle { window: window.clone() }).await {
            eprintln!("burrow: cannot serve the request handle: {e}");
        }
        let exe = self.exe.clone();
        let w = window.clone();
        let out = blocking::unblock(move || run_picker(&exe, &req, &w)).await;
        let _ = server.remove::<Handle, _>(&path).await;
        match out {
            Ok(Some(a)) => (DONE, results(mode, a, &filters)),
            Ok(None) => (CANCELLED, Results::new()),
            Err(e) => {
                eprintln!("burrow: the picker failed: {e}");
                (FAILED, Results::new())
            }
        }
    }
}

/// The running picker of one request. `closed` covers a request that ends before its window starts.
#[derive(Clone, Default)]
struct Window {
    state: Arc<Mutex<(Option<Child>, bool)>>,
}

impl Window {
    fn close(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.1 = true;
        if let Some(c) = &mut s.0 {
            let _ = c.kill();
        }
    }
}

/// The app that asked can close its request. The picker then goes away.
struct Handle {
    window: Window,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Handle {
    fn close(&self) {
        self.window.close();
    }
}

/// Runs a picker window until it closes. `None` means that the user cancelled.
fn run_picker(exe: &PathBuf, req: &Request, w: &Window) -> Result<Option<Answer>, String> {
    let (mut stdin, mut stdout) = {
        let mut s = w.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.1 {
            return Ok(None);
        }
        let mut child = Command::new(exe).args([PICK, "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let pipes = (child.stdin.take().ok_or("no stdin")?, child.stdout.take().ok_or("no stdout")?);
        s.0 = Some(child);
        pipes
    };
    let sent = stdin.write_all(req.to_json().as_bytes());
    drop(stdin);
    let mut out = String::new();
    let read = stdout.read_to_string(&mut out);
    let mut s = w.state.lock().unwrap_or_else(|e| e.into_inner());
    let status = s.0.take().map(|mut c| c.wait()).transpose().map_err(|e| e.to_string())?;
    if let Some(a) = Answer::from_json(&out) {
        return Ok(Some(a));
    }
    if s.1 {
        return Ok(None);
    }
    sent.map_err(|e| e.to_string())?;
    read.map_err(|e| e.to_string())?;
    match status {
        Some(st) if !st.success() => Err(st.to_string()),
        _ => Ok(None),
    }
}

// ---- D-Bus values ----

fn get<T: TryFrom<OwnedValue>>(o: &Options, key: &str) -> Option<T> {
    T::try_from(o.get(key)?.try_clone().ok()?).ok()
}

fn flag(o: &Options, key: &str) -> bool {
    get(o, key).unwrap_or(false)
}

fn string(o: &Options, key: &str) -> String {
    get(o, key).unwrap_or_default()
}

/// Paths come as bytes with a NUL at the end.
fn path(o: &Options, key: &str) -> Option<PathBuf> {
    let mut b: Vec<u8> = get(o, key)?;
    while b.last() == Some(&0) {
        b.pop();
    }
    (!b.is_empty()).then(|| PathBuf::from(OsString::from_vec(b)))
}

fn current_filter(o: &Options) -> Option<WireFilter> {
    get(o, "current_filter")
}

fn wire_filters(o: &Options) -> Vec<WireFilter> {
    let list: Vec<WireFilter> = get(o, "filters").unwrap_or_default();
    // An app may send one fixed filter and no list.
    if list.is_empty() { current_filter(o).into_iter().collect() } else { list }
}

fn request(mode: Mode, parent: String, title: String, o: &Options, filters: &[WireFilter]) -> Request {
    let file = path(o, "current_file");
    let name = match &file {
        Some(f) if string(o, "current_name").is_empty() => f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        _ => string(o, "current_name"),
    };
    let choices: Vec<WireChoice> = get(o, "choices").unwrap_or_default();
    let names: Vec<Vec<u8>> = get(o, "files").unwrap_or_default();
    Request {
        mode,
        multiple: flag(o, "multiple"),
        title,
        // GTK apps mark the mnemonic letter with an underscore.
        accept: string(o, "accept_label").replace('_', ""),
        parent,
        folder: path(o, "current_folder").or_else(|| file.and_then(|f| f.parent().map(PathBuf::from))),
        name,
        names: names.iter().map(|b| String::from_utf8_lossy(b).trim_end_matches('\0').to_string()).collect(),
        filters: filters
            .iter()
            .map(|(name, rules)| {
                let of = |kind: u32| rules.iter().filter(|(k, _)| *k == kind).map(|(_, s)| s.clone()).collect();
                Filter { name: name.clone(), globs: of(0), mimes: of(1) }
            })
            .collect(),
        filter: current_filter(o).and_then(|c| filters.iter().position(|f| *f == c)).unwrap_or(0),
        choices: choices.into_iter().map(|(id, label, options, value)| Choice { id, label, options, value }).collect(),
    }
}

fn results(mode: Mode, a: Answer, filters: &[WireFilter]) -> Results {
    let mut out = Results::new();
    let mut put = |key: &str, v: Value<'_>| {
        if let Ok(v) = v.try_to_owned() {
            out.insert(key.to_string(), v);
        }
    };
    put("uris", a.uris.into());
    put("choices", a.choices.into());
    if let Some(f) = a.filter.and_then(|i| filters.get(i)) {
        put("current_filter", Value::new(f.clone()));
    }
    if !mode.saves() {
        put("writable", true.into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(v: Value<'_>) -> OwnedValue {
        v.try_to_owned().unwrap()
    }

    #[test]
    fn reads_the_options_of_a_request() {
        let png: WireFilter = ("PNG".into(), vec![(0, "*.png".into()), (1, "image/png".into())]);
        let all: WireFilter = ("All".into(), vec![(0, "*".into())]);
        let o: Options = HashMap::from([
            ("multiple".into(), opt(true.into())),
            ("accept_label".into(), opt("_Upload".into())),
            ("current_folder".into(), opt(b"/tmp\0".to_vec().into())),
            ("filters".into(), opt(Value::new(vec![all.clone(), png.clone()]))),
            ("current_filter".into(), opt(Value::new(png.clone()))),
            ("choices".into(), opt(Value::new(vec![("ro".to_string(), "Read only".to_string(), Vec::<(String, String)>::new(), "true".to_string())]))),
        ]);
        let filters = wire_filters(&o);
        let r = request(Mode::Open, "wayland:x".into(), "Pick".into(), &o, &filters);
        assert!(r.multiple);
        assert_eq!(r.accept, "Upload");
        assert_eq!(r.folder, Some(PathBuf::from("/tmp")));
        assert_eq!(r.filter, 1);
        assert_eq!(r.filters[1], Filter { name: "PNG".into(), globs: vec!["*.png".into()], mimes: vec!["image/png".into()] });
        assert_eq!(r.choices[0].value, "true");

        let out = results(Mode::Open, Answer { uris: vec!["file:///a".into()], filter: Some(1), choices: Vec::new() }, &filters);
        assert_eq!(out["uris"].value_signature().to_string(), "as");
        assert_eq!(out["choices"].value_signature().to_string(), "a(ss)");
        assert_eq!(out["current_filter"].value_signature().to_string(), "(sa(us))");
    }
}
