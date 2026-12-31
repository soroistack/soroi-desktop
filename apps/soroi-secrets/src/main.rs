#[macro_use]
extern crate soroi_desktop_report;

mod api;
mod app;
mod autotype;
mod backup;
mod cloud;
mod codes;
mod connect;
mod demo;
mod generate;
mod ipc;
mod keystore;
mod kit;
mod mask;
mod model;
mod nativehost;
mod passkeys;
mod qr;
mod refs;
mod relay;
mod requests;
mod run;
mod settings;
mod signin;
mod store;
mod sync;
mod theme;
mod totp;
mod vault;
mod views;

use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;

const USAGE: &str = "usage: soroi-secrets [--demo] [--theme <name>] [--settings]
       soroi-secrets run [--vault <name>] [--env-file <path>]... -- <command> [args...]
       soroi-secrets fill
       soroi-secrets backup open <file>
       soroi-secrets browsers

  (none)   Opens Secrets. A second start brings the open window forward.
  run      Starts a command with the secret:// values from .env filled in, after you approve it
           in Secrets. Output that shows a secret prints *** instead.
  fill     The fill shortcut. In a browser it does nothing (the extension takes the same key).
           In other windows it opens a picker and types the next step: username, password, code.
  backup   `backup open <file>` prints a plain export of a backup file. It asks for the master
           password and the secret key. No server and no app window needed.
  browsers Connects Chrome, Chromium, Brave, Edge, Vivaldi and Firefox to Secrets (native messaging).
  --demo   A made-up vault in a temp folder, for screenshots.
  --theme  system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
           catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

The vault is saved encrypted in ~/.local/share/soroi-secrets.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str =
    "https://abc238c7071be615dfc53a0617bf508f@monitor.soroi.dev/desktop-secrets";

fn main() {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init(
        "soroi-secrets",
        ERRORS_DSN,
        env!("CARGO_PKG_VERSION"),
        crash_reports,
    );
    let args: Vec<String> = std::env::args().skip(1).collect();
    if nativehost::is_host_call(&args) {
        nativehost::run();
        return;
    }
    let code = match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            0
        }
        Some("-V" | "--version") => {
            println!("soroi-secrets {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("run") => run::main(&args[1..]),
        Some("fill") => fill(),
        Some("backup") => backup_cli(&args[1..]),
        Some("browsers") => match nativehost::install() {
            Ok(v) if v.is_empty() => {
                eprintln!("soroi-secrets: no browser profile found");
                1
            }
            Ok(v) => {
                v.iter().for_each(|p| println!("{}", p.display()));
                0
            }
            Err(e) => {
                eprintln!("soroi-secrets: {e}");
                1
            }
        },
        _ => gui(&args),
    };
    std::process::exit(code);
}

fn fill() -> i32 {
    let window = autotype::active_window();
    if autotype::is_browser(&window) {
        return 0;
    }
    match ipc::ask_starting(&ipc::Ask::AutoType { window }) {
        Ok(v)
            if v.get("ok") == Some(&serde_json::Value::Bool(true))
                || v.get("cancelled").is_some() =>
        {
            0
        }
        Ok(v) => {
            eprintln!(
                "soroi-secrets: {}",
                v.get("error").and_then(|e| e.as_str()).unwrap_or("failed")
            );
            1
        }
        Err(e) => {
            eprintln!("soroi-secrets: {e}");
            1
        }
    }
}

/// Reads a line from the terminal without showing it.
fn read_hidden(prompt: &str) -> Result<zeroize::Zeroizing<String>, String> {
    let tty = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .map_err(|e| format!("no terminal: {e}"))?;
    use std::os::fd::AsRawFd;
    let fd = tty.as_raw_fd();
    let mut old: libc::termios = unsafe { std::mem::zeroed() };
    // tcgetattr/tcsetattr only read and write the termios struct.
    let have = unsafe { libc::tcgetattr(fd, &mut old) } == 0;
    if have {
        let mut quiet = old;
        quiet.c_lflag &= !libc::ECHO;
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &quiet) };
    }
    let mut out = &tty;
    let _ = write!(out, "{prompt}");
    let _ = out.flush();
    let mut line = zeroize::Zeroizing::new(String::new());
    let res = std::io::BufReader::new(&tty).read_line(&mut line);
    if have {
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &old) };
    }
    let _ = writeln!(out);
    res.map_err(|e| e.to_string())?;
    let trimmed = zeroize::Zeroizing::new(line.trim_end_matches(['\n', '\r']).to_string());
    Ok(trimmed)
}

fn backup_cli(args: &[String]) -> i32 {
    let [verb, file] = args else {
        eprintln!("usage: soroi-secrets backup open <file>");
        return 2;
    };
    if verb != "open" {
        eprintln!("usage: soroi-secrets backup open <file>");
        return 2;
    }
    let run = || -> Result<(), String> {
        let (account, copy) = backup::Backup::read(std::path::Path::new(file))?.parts();
        let password = read_hidden("Master password: ")?;
        let secret = read_hidden("Secret key (A1-…): ")?;
        let s = vault::Session::open_backup(account, copy, &password, &secret)?;
        eprintln!("soroi-secrets: the export below holds every secret in plain text");
        let mut text = zeroize::Zeroizing::new(
            serde_json::to_string_pretty(&backup::export(&s)).map_err(|e| e.to_string())?,
        );
        text.push('\n');
        std::io::stdout()
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())
    };
    match run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("soroi-secrets: {e}");
            1
        }
    }
}

fn gui(args: &[String]) -> i32 {
    let opts = app::Options::parse(args).unwrap_or_else(|e| {
        eprintln!("soroi-secrets: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut listener = None;
    let mut first = None;
    if !opts.demo {
        if ipc::running() {
            // Another Secrets runs: bring it forward. A serve start found one already serving.
            if !opts.serve {
                let _ = ipc::ask(&ipc::Ask::Focus);
            }
            return 0;
        }
        let l = match ipc::bind() {
            Ok(l) => l,
            Err(e) => {
                eprintln!("soroi-secrets: {e}");
                return 1;
            }
        };
        if opts.serve {
            let Some((ask, stream)) = ipc::accept_one(&l, Duration::from_secs(5)) else {
                ipc::release();
                return 0;
            };
            if matches!(ask, ipc::Ask::PasskeyCancel { .. }) {
                ipc::respond(&stream, &serde_json::json!({ "ok": true }));
                ipc::release();
                return 0;
            }
            let session = vault::Session::unlock_quick(store::Store::open()).and_then(Result::ok);
            if let Some((answer, job)) = requests::fast(session.as_ref(), &ask) {
                drop(session);
                ipc::respond(&stream, &answer);
                if let Some((_, value)) = job {
                    // No window opened, so the window that asked still has focus.
                    if let Err(e) = autotype::type_text(&value) {
                        eprintln!("soroi-secrets: auto-type: {e}");
                    }
                }
                ipc::release();
                return 0;
            }
            first = Some(ipc::pending(ask, stream));
        }
        listener = Some(l);
    }
    let serve = opts.serve;
    let size = if serve {
        views::request::SIZE
    } else {
        [1180.0, 760.0]
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Secrets")
        .with_app_id("soroi-secrets")
        .with_inner_size(size)
        .with_min_inner_size([400.0, 420.0]);
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let type_later: app::TypeLater = Arc::new(Mutex::new(None));
    let later = type_later.clone();
    let res = eframe::run_native(
        "Secrets",
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts, listener, first, later)))),
    );
    if let Err(e) = res {
        eprintln!("soroi-secrets: {e}");
        return 1;
    }
    let job = type_later.lock().ok().and_then(|mut l| l.take());
    if let Some((address, value)) = job {
        app::type_into(&address, &value);
    }
    0
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/icons/soroi-secrets-256.png"
    )));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    })
}
