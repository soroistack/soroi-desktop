//! Starts Chromium and connects it to the rest of the app.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cef::*;
use serde_json::{Value, json};
use soroi_desktop_theme::{Palette, window};

use crate::access::{self, Access};
use crate::pages::{self, Instead};
use crate::settings::{self, Dirs, Run};
use crate::{address, apps, demo, extension, links, lists, names, plain, search, tabs, theme, tools, trim};

const NEW_TAB: &str = "chrome://newtab/";
/// The window opens after this time also when the extension did not start.
const START_TIME: Duration = Duration::from_secs(4);
const LISTS_TIME: Duration = Duration::from_secs(10);

pub struct Start {
    pub dirs: Dirs,
    pub run: Run,
    pub url: Option<String>,
}

static APP: OnceLock<AppData> = OnceLock::new();

struct AppData {
    start: Start,
    started: SystemTime,
    token: String,
    signal: String,
    lists_ready: bool,
    /// The theme of the desktop, when Rove knows it.
    palette: Option<Palette>,
    /// Asked for at the start: after an update, the running file has no path any more.
    program: PathBuf,
}

thread_local! {
    static ACCESS: RefCell<Option<Access>> = const { RefCell::new(None) };
    static WINDOW_IS_OPEN: Cell<bool> = const { Cell::new(false) };
    static PAGES_ARE_OPEN: Cell<bool> = const { Cell::new(false) };
    /// Pages for tabs in the background. They open when the window has its first tab.
    static LATER: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Chromium starts this program again for each of its helper processes. True: this is one of them, and it is done.
pub fn is_helper_process() -> bool {
    if !std::env::args().any(|arg| arg.starts_with("--type=")) {
        return false;
    }
    api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = args::Args::new();
    std::process::exit(execute_process(Some(args.as_main_args()), Some(&mut Helper::new()), std::ptr::null_mut()));
}

pub fn run(start: Start) -> Result<(), String> {
    api_hash(sys::CEF_API_VERSION_LAST, 0);
    let lists_ready = lists::are_ready(&start.dirs.lists) || get_first_lists(&start.dirs.lists);
    let palette = soroi_desktop_theme::detect_system();
    let (token, signal) =
        extension::write(&start.dirs.extension, &start.dirs.lists, palette, matches!(start.run, Run::Space(_)))
            .map_err(|e| format!("cannot start: {e}"))?;
    // Chromium takes the icon and the name of its windows from here.
    unsafe { std::env::set_var("CHROME_DESKTOP", "rove.desktop") };
    // Chromium hides "Translate" when it has no key for the services of Google. The translation itself needs none.
    unsafe { std::env::set_var("GOOGLE_API_KEY", "none") };
    let first_run = !start.dirs.data.exists();
    let files = library_dir();
    let languages = files.join("locales");
    let languages = names::write(&languages, &start.dirs.lists).unwrap_or_else(|e| {
        eprintln!("rove: the menus say Chromium: {e}");
        languages
    });
    let settings = Settings {
        root_cache_path: path(&start.dirs.data),
        cache_path: path(&start.dirs.data.join("Default")),
        resources_dir_path: path(&files),
        locales_dir_path: path(&languages),
        log_severity: LogSeverity::DISABLE,
        ..Default::default()
    };
    let program = std::env::current_exe().unwrap_or("rove".into());
    let _ = APP.set(AppData { start, started: SystemTime::now(), token, signal, lists_ready, palette, program });
    let args = args::Args::new();
    let mut app = Rove::new(first_run);
    if initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) != 1 {
        // Another Rove runs with this profile. It opens the page.
        return Ok(());
    }
    run_message_loop();
    ACCESS.take();
    shutdown();
    Ok(())
}

fn app() -> &'static AppData {
    APP.get().expect("the app data is set before Chromium starts")
}

fn path(path: &Path) -> CefString {
    path.to_string_lossy().as_ref().into()
}

/// The folder of `libcef.so`. Its data files are next to it.
fn library_dir() -> PathBuf {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let library = maps.lines().find_map(|l| l.find('/').map(|at| &l[at..]).filter(|p| p.ends_with("/libcef.so")));
    library.and_then(|p| Path::new(p).parent()).unwrap_or(Path::new("/usr/lib/rove")).to_path_buf()
}

wrap_app! {
    struct Helper {}

    impl App {
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            pages::register(registrar);
        }
    }
}

wrap_app! {
    struct Rove { first_run: bool }

    impl App {
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            pages::register(registrar);
        }

        fn on_before_command_line_processing(&self, _process: Option<&CefString>, line: Option<&mut CommandLine>) {
            let Some(line) = line else { return };
            let dir = &app().start.dirs.extension;
            let mut extensions = dir.to_string_lossy().into_owned();
            if app().palette.is_some() {
                extensions = format!("{extensions},{}", extension::theme_dir(dir).display());
            }
            line.append_switch_with_value(Some(&"load-extension".into()), Some(&extensions.as_str().into()));
            // Without this, Chromium shows tips about its own features.
            line.append_switch_with_value(Some(&"propagate-iph-for-testing".into()), Some(&"".into()));
            // Chromium keeps no page with an `unload` script for the back button. New versions ignore these scripts.
            line.append_switch_with_value(Some(&"enable-features".into()), Some(&"DeprecateUnload".into()));
            // With the key for "Translate", Chromium also asks Google for models of its AI helpers. Nothing answers here.
            line.append_switch_with_value(
                Some(&"optimization-guide-service-get-models-url".into()),
                Some(&"https://localhost:1/".into()),
            );
            if app().start.run == Run::Demo {
                // The demo must not ask for the passwords of the desktop.
                line.append_switch_with_value(Some(&"password-store".into()), Some(&"basic".into()));
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(Events::new(self.first_run))
        }
    }
}

wrap_browser_process_handler! {
    struct Events { first_run: bool }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            pages::serve();
            if self.first_run {
                set_first_choices();
            }
            trim::apply();
            theme::apply(app().palette, space().is_some());
            // On tiling desktops this takes away the window buttons, because these desktops draw no title bar.
            if !window::own_bar(&window::load()) {
                set_preference("browser.custom_chrome_frame", &json!(false));
            }
            block_in_private_windows();
            let dirs = &app().start.dirs;
            apps::load(&dirs.apps);
            links::load(&dirs.links);
            // For the test, which cannot press the buttons in the settings.
            if let Ok(key) = std::env::var("ROVE_DEMO_KEY")
                && app().start.run == Run::Demo
            {
                apps::add("Test", key);
            }
            update_ai_access();
            if app().lists_ready {
                // New lists are used at the next start.
                std::thread::spawn(|| lists::update(&dirs.lists).inspect_err(|e| eprintln!("rove: {e}")));
            }
            std::thread::spawn(|| {
                std::thread::sleep(START_TIME);
                tabs::post(|| open_window(NEW_TAB));
            });
        }

        fn default_client(&self) -> Option<Client> {
            Some(Window::new())
        }

        fn on_already_running_app_relaunch(&self, line: Option<&mut CommandLine>, dir: Option<&CefString>) -> i32 {
            let mut inputs = CefStringList::new();
            if let Some(line) = line {
                line.arguments(Some(&mut inputs));
            }
            let dir = dir.map(CefString::to_string).unwrap_or_default();
            let url = inputs.into_iter().next().and_then(|input| crate::typed_address(Path::new(&dir), &input));
            match url {
                Some(url) => open_tab(&url, false),
                None => tabs::send_to_any("Target.createTarget", json!({ "url": NEW_TAB, "newWindow": true })),
            }
            1
        }
    }
}

/// Chromium reads the lists when it starts, so the first start waits for them. A slow download goes on for the next start.
fn get_first_lists(dir: &Path) -> bool {
    let dir = dir.to_path_buf();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || send.send(lists::update(&dir)));
    match receive.recv_timeout(LISTS_TIME) {
        Ok(result) => result.inspect_err(|e| eprintln!("rove: {e}")).is_ok(),
        Err(_) => false,
    }
}

/// What a new profile starts with. The person can change all of it.
fn set_first_choices() {
    set_preference("extensions.pinned_extensions", &json!([extension::ID]));
    set_preference("devtools.preferences", &json!({ "currentDockState": "\"right\"" }));
    search::choose(search::FIRST);
}

pub fn set_preference(name: &str, value: &Value) {
    set_in(request_context_get_global_context(), name, value);
}

/// Some choices belong to the whole app and not to the profile.
pub fn set_app_preference(name: &str, value: &Value) {
    set_in(preference_manager_get_global(), name, value);
}

fn set_in(store: Option<impl ImplPreferenceManager>, name: &str, value: &Value) {
    // An empty string is a null pointer for CEF, and it refuses that.
    let mut error = CefString::from(" ");
    let mut value = parse_json(Some(&value.to_string().as_str().into()), JsonParserOptions::default());
    if store.is_none_or(|s| s.set_preference(Some(&name.into()), value.as_mut(), Some(&mut error)) != 1) {
        eprintln!("rove: cannot set {name}: {error}");
    }
}

pub fn preference(name: &str) -> Option<cef::Value> {
    request_context_get_global_context()?.preference(Some(&name.into()))
}

/// The extension blocks in private windows too. Chromium has this choice only on its own page.
fn block_in_private_windows() {
    const EXTENSIONS: &str = "extensions.settings";
    let json = preference(EXTENSIONS).map(|mut value| write_json(Some(&mut value), JsonWriterOptions::default()));
    let mut all: Value = json.and_then(|json| serde_json::from_str(&tabs::text(&json)).ok()).unwrap_or(json!({}));
    if all[extension::ID]["incognito"] != json!(true) {
        all[extension::ID]["incognito"] = json!(true);
        set_preference(EXTENSIONS, &all);
    }
}

pub fn token() -> &'static str {
    &app().token
}

/// The secret part in the names of the events between the scripts of Rove.
pub fn signal() -> &'static str {
    &app().signal
}

/// What the demo shows as blocked on the last days.
pub fn sample() -> Option<Vec<u32>> {
    (app().start.run == Run::Demo).then(|| demo::BLOCKED.to_vec())
}

/// In milliseconds, like the clock of the extension.
pub fn started() -> u64 {
    app().started.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

pub fn space() -> Option<&'static str> {
    match &app().start.run {
        Run::Space(name) => Some(name),
        _ => None,
    }
}

pub fn palette() -> Option<Palette> {
    app().palette
}

pub fn lists_ready() -> bool {
    app().lists_ready
}

/// What an AI app has to start. Its key comes after it.
pub fn mcp_command() -> Vec<String> {
    let which = match &app().start.run {
        Run::Main => None,
        Run::Space(name) => Some(format!("--space={name}")),
        Run::Demo => Some("--demo".into()),
    };
    [&*app().program.to_string_lossy(), "mcp"].into_iter().map(Into::into).chain(which).collect()
}

pub fn connect_app(name: &str) {
    match settings::random_key() {
        Ok(key) => apps::add(name, key),
        Err(e) => eprintln!("rove: cannot make a key: {e}"),
    }
    update_ai_access();
}

pub fn disconnect_app(key: &str) {
    apps::remove(key);
    update_ai_access();
}

/// Without connected apps there is no socket file and no DevTools session.
fn update_ai_access() {
    let on = !apps::list().is_empty();
    if on == ACCESS.with_borrow(Option::is_some) {
        return;
    }
    ACCESS.take();
    let access = if on {
        let access = access::socket_path(&app().start.run).and_then(Access::start);
        access.inspect_err(|e| eprintln!("rove: AI access did not start: {e}")).ok()
    } else {
        None
    };
    tabs::set_ai_access(access.is_some());
    ACCESS.set(access);
}

/// Opens the window with an empty tab when the extension is late.
fn open_window(url: &str) {
    if WINDOW_IS_OPEN.replace(true) {
        return;
    }
    let info = WindowInfo { runtime_style: RuntimeStyle::CHROME, ..Default::default() };
    let settings = BrowserSettings::default();
    browser_host_create_browser(Some(&info), Some(&mut Window::new()), Some(&url.into()), Some(&settings), None, None);
}

/// Opens a tab in the window that is there.
pub fn open_tab(url: &str, background: bool) {
    tabs::send_to_any("Target.createTarget", json!({ "url": url, "background": background }));
}

fn open_other_app(browser: &mut Browser, url: &str, clicked: bool) -> bool {
    if tabs::ai_works_in(Some(browser)) {
        return true;
    }
    if !address::is_mail(url) || has_mail_app() {
        return false;
    }
    if clicked {
        let (id, page) = (browser.identifier(), address::in_gmail(url));
        tabs::post(move || {
            let frame = tabs::with(id, |tab| tab.browser()).and_then(|browser| browser.main_frame());
            match frame.filter(|frame| tabs::text(&frame.url()).is_empty()) {
                Some(frame) => frame.load_url(Some(&page.as_str().into())),
                None => open_tab(&page, false),
            }
        });
    }
    true
}

fn has_mail_app() -> bool {
    let answer = Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/mailto"]).output();
    answer.is_ok_and(|answer| !answer.stdout.trim_ascii().is_empty())
}

/// Opens the page of a link that an AI app made.
fn open_link(tab: i32, page: String, link: Value) {
    std::thread::spawn(move || {
        if let Err(e) = links::prepare(tab, &page, &link) {
            eprintln!("rove: {e}");
        }
        tabs::post(move || {
            if let Some(frame) = tabs::with(tab, |tab| tab.browser()).and_then(|browser| browser.main_frame()) {
                frame.load_url(Some(&page.as_str().into()));
            }
        });
    });
}

/// Makes the side tabs small or wide in the window of this tab. `target` is its id in DevTools, the only one that the
/// extension and this app both know.
pub fn toggle_side_tabs(target: String) {
    std::thread::spawn(move || {
        let is_it = |tab: &i32| {
            tools::listen(*tab).is_ok()
                && tools::cdp(*tab, "Target.getTargetInfo", json!({}))
                    .is_ok_and(|answer| answer["targetInfo"]["targetId"] == target.as_str())
        };
        let Some(tab) = tabs::all_ids().unwrap_or_default().into_iter().find(is_it) else { return };
        tabs::post(move || {
            let command = trim::id("IDC_TOGGLE_VERTICAL_TABS_COLLAPSE");
            let host = tabs::with(tab, |tab| tab.browser()).and_then(|browser| browser.host());
            // With the tabs on top there is nothing to do.
            if let Some(host) = host.filter(|host| host.can_execute_chrome_command(command) == 1) {
                host.execute_chrome_command(command, WindowOpenDisposition::CURRENT_TAB);
            }
        });
    });
}

/// Opens a page of Rove in this tab. These pages do not work in private windows, so there it is a tab in a normal one.
pub fn open_page(tab: i32, page: &str) {
    let normal = tabs::with(tab, |tab| (!tab.private).then(|| tab.browser())).flatten();
    match normal.and_then(|browser| browser.main_frame()) {
        Some(frame) => frame.load_url(Some(&page.into())),
        None => open_tab(page, false),
    }
}

/// The extension blocks now, so pages can open.
pub fn open_pages() {
    let start = &app().start;
    if PAGES_ARE_OPEN.replace(true) {
        return;
    }
    if let Some(palette) = app().palette {
        theme::tint_menus(palette);
    }
    let mut urls = if start.run == Run::Demo { demo::start() } else { start.url.iter().cloned().collect() };
    if WINDOW_IS_OPEN.get() {
        for (at, url) in urls.iter().enumerate() {
            open_tab(url, at > 0);
        }
    } else if urls.is_empty() {
        open_window(NEW_TAB);
    } else {
        open_window(&urls.remove(0));
        LATER.set(urls);
    }
}

wrap_client! {
    struct Window {}

    impl Client {
        // No life span handler: with one, CEF opens links for a new tab in a new window.
        fn frame_handler(&self) -> Option<FrameHandler> {
            Some(Frames::new())
        }

        fn command_handler(&self) -> Option<CommandHandler> {
            Some(trim::Commands::new())
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(trim::Menus::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(Requests::new())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(Display::new())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(Load::new())
        }

        fn dialog_handler(&self) -> Option<DialogHandler> {
            Some(Dialogs::new())
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(Downloads::new())
        }
    }
}

wrap_frame_handler! {
    struct Frames {}

    impl FrameHandler {
        /// The first main frame is a new tab, and no new one is a closed tab.
        fn on_main_frame_changed(&self, browser: Option<&mut Browser>, old: Option<&mut Frame>, new: Option<&mut Frame>) {
            let Some(browser) = browser else { return };
            if old.is_none() {
                tabs::added(browser);
                // The window gets its first tab after this call.
                tabs::post(|| LATER.take().iter().for_each(|url| open_tab(url, true)));
            }
            if new.is_none() && tabs::removed(browser.identifier()) {
                plain::close_all();
                quit_message_loop();
            }
        }
    }
}

wrap_request_handler! {
    struct Requests {}

    impl RequestHandler {
        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _is_navigation: i32,
            _is_download: i32,
            _initiator: Option<&CefString>,
            _disable_default: Option<&mut i32>,
        ) -> Option<ResourceRequestHandler> {
            address::opens_other_app(&tabs::text(&request?.url())).then(OtherApps::new)
        }

        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            gesture: i32,
            _redirect: i32,
        ) -> i32 {
            let (Some(browser), Some(frame), Some(request)) = (browser, frame, request) else { return 0 };
            let url = tabs::text(&request.url());
            if address::opens_other_app(&url) {
                return open_other_app(browser, &url, gesture == 1).into();
            }
            if frame.is_main() != 1 {
                return 0;
            }
            let id = browser.identifier();
            if let Some((page, link)) = links::find(&url) {
                open_link(id, page, link);
                return 1;
            }
            let Some(instead) = pages::instead_of(&url) else { return 0 };
            tabs::post(move || {
                let Some(browser) = tabs::with(id, |tab| tab.browser()) else { return };
                match instead {
                    Instead::Page(page) => open_page(id, &page),
                    Instead::Plain => {
                        plain::open(&url);
                        let is_empty = browser.main_frame().is_none_or(|f| tabs::text(&f.url()).is_empty());
                        // The tab was only there for this page.
                        if let Some(host) = browser.host().filter(|_| is_empty) {
                            host.close_browser(0);
                        }
                    }
                }
            });
            1
        }
    }
}

wrap_resource_request_handler! {
    struct OtherApps {}

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            ReturnValue::CONTINUE
        }

        fn on_protocol_execution(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            allow: Option<&mut i32>,
        ) {
            if let Some(allow) = allow {
                *allow = 1;
            }
        }
    }
}

wrap_display_handler! {
    struct Display {}

    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let (Some(browser), Some(title)) = (browser, title) {
                tabs::with(browser.identifier(), |tab| tab.title = title.to_string());
            }
        }
    }
}

wrap_load_handler! {
    struct Load {}

    impl LoadHandler {
        fn on_loading_state_change(&self, browser: Option<&mut Browser>, is_loading: i32, _back: i32, _forward: i32) {
            if let Some(browser) = browser
                && is_loading == 1
            {
                tabs::with(browser.identifier(), |tab| tab.error = None);
            }
        }

        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            code: Errorcode,
            text: Option<&CefString>,
            url: Option<&CefString>,
        ) {
            let (Some(browser), Some(frame), Some(text), Some(url)) = (browser, frame, text, url) else { return };
            // A download or a new address ends the old load, which is no error.
            if frame.is_main() == 1 && code != Errorcode::ABORTED {
                let error = format!("{text} {}", crate::address::without_secrets(&url.to_string()));
                tabs::with(browser.identifier(), |tab| tab.error = Some(error));
            }
        }
    }
}

wrap_dialog_handler! {
    struct Dialogs {}

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            browser: Option<&mut Browser>,
            _mode: FileDialogMode,
            _title: Option<&CefString>,
            _path: Option<&CefString>,
            _filters: Option<&mut CefStringList>,
            _extensions: Option<&mut CefStringList>,
            _descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> i32 {
            let refused = tabs::ai_works_in(browser);
            if let Some(callback) = callback
                && refused
            {
                callback.cancel();
            }
            refused.into()
        }
    }
}

wrap_download_handler! {
    struct Downloads {}

    impl DownloadHandler {
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _m: Option<&CefString>) -> i32 {
            1
        }

        // "Handled" without an answer cancels the download.
        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            _item: Option<&mut DownloadItem>,
            _name: Option<&CefString>,
            _callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            tabs::ai_works_in(browser).into()
        }
    }
}
