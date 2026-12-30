//! Shows the web pages of one side, on the Chromium of Rove. Twofold starts one of these for each side, so the two sides
//! never share a login. Orders come in as lines of JSON, and what happens in the pages goes out the same way.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use cef::*;
use serde_json::{Value, json};

// Here and not in build.rs, because the library has to come before the C library, and `twofold` itself does not need it.
#[cfg(not(no_cef))]
#[link(name = "cef")]
unsafe extern "C" {}

const SIGN: &str = "twofold:";
/// Twofold finds the pane of a window with it. The same name is in `desk.rs`.
const EMPTY: &str = "about:blank";
const TITLE: &str = "twofold-page-";

thread_local! {
    static PAGES: RefCell<HashMap<u32, Page>> = RefCell::default();
}

struct Page {
    window: Window,
    browser: Browser,
    _session: Option<Registration>,
}

fn main() {
    if cfg!(no_cef) {
        fail("this build has no Chromium. Install Rove, or see apps/twofold/README.md");
    }
    api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = args::Args::new();
    if std::env::args().any(|arg| arg.starts_with("--type=")) {
        // Chromium starts this program again for each of its helper processes.
        std::process::exit(execute_process(Some(args.as_main_args()), None, std::ptr::null_mut()));
    }
    let Some(data) = std::env::args().nth(1).map(PathBuf::from) else { fail("usage: twofold-web <data folder>") };
    let files = library_dir();
    let settings = Settings {
        root_cache_path: path(&data),
        cache_path: path(&data.join("Default")),
        resources_dir_path: path(&files),
        locales_dir_path: path(&files.join("locales")),
        log_severity: LogSeverity::DISABLE,
        persist_session_cookies: 1,
        ..Default::default()
    };
    if initialize(Some(args.as_main_args()), Some(&settings), Some(&mut Web::new()), std::ptr::null_mut()) != 1 {
        fail("Chromium did not start");
    }
    run_message_loop();
    shutdown();
}

fn fail(text: &str) -> ! {
    tell(json!({ "failed": text }));
    std::process::exit(1);
}

fn tell(event: Value) {
    let _ = writeln!(std::io::stdout().lock(), "{event}");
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
    struct Web {}

    impl App {
        fn on_before_command_line_processing(&self, _process: Option<&CefString>, line: Option<&mut CommandLine>) {
            let Some(line) = line else { return };
            line.append_switch_with_value(Some(&"ozone-platform".into()), Some(&"wayland".into()));
            // The pages must not ask for the passwords of the desktop.
            line.append_switch_with_value(Some(&"password-store".into()), Some(&"basic".into()));
            // A page behind another one goes on loading.
            for switch in ["disable-background-timer-throttling", "disable-renderer-backgrounding", "hide-crash-restore-bubble"] {
                line.append_switch(Some(&switch.into()));
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(Events::new())
        }
    }
}

wrap_browser_process_handler! {
    struct Events {}

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            std::thread::spawn(|| {
                for line in std::io::stdin().lines().map_while(Result::ok) {
                    if let Ok(order) = serde_json::from_str(&line) {
                        post(move || obey(&order));
                    }
                }
                // Twofold is gone.
                post(quit_message_loop);
            });
        }
    }
}

fn obey(order: &Value) {
    let slot = order["slot"].as_u64().unwrap_or_default() as u32;
    let text = |name: &str| order[name].as_str().unwrap_or_default().to_string();
    match order["do"].as_str() {
        Some("open") => open(slot, order.clone()),
        Some("close") => {
            // The window and the page call back into the list while they close.
            let page = PAGES.with_borrow_mut(|pages| pages.remove(&slot));
            if let Some(page) = page {
                page.window.close();
            }
        }
        Some("view") => with(slot, |browser| set_view(browser, &order["view"])),
        Some("reload") => with(slot, Browser::reload_ignore_cache),
        Some("run") => with(slot, |browser| {
            if let Some(frame) = browser.main_frame() {
                frame.execute_java_script(Some(&text("code").as_str().into()), None, 0);
            }
        }),
        _ => {}
    }
}

fn with(slot: u32, f: impl FnOnce(&Browser)) {
    let browser = PAGES.with_borrow(|pages| pages.get(&slot).map(|page| page.browser.clone()));
    if let Some(browser) = browser {
        f(&browser);
    }
}

fn open(slot: u32, order: Value) {
    let settings = BrowserSettings::default();
    let view = browser_view_create(
        Some(&mut Pane::new(slot)),
        Some(&EMPTY.into()),
        Some(&settings),
        None,
        None,
        Some(&mut PaneView::new()),
    );
    window_create_top_level(Some(&mut PaneWindow::new(slot, Arc::new(order), RefCell::new(view))));
}

/// The page gets its cookies, its size and the script of Twofold first.
fn load(slot: u32, browser: &Browser, order: &Value) -> Option<Registration> {
    let first = Arc::new(Mutex::new(Some(order["url"].clone())));
    let session = browser.host()?.add_dev_tools_message_observer(Some(&mut Session::new(slot, first)));
    send(browser, "Page.enable", json!({}));
    if order["cookies"].as_array().is_some_and(|c| !c.is_empty()) {
        send(browser, "Network.setCookies", json!({ "cookies": order["cookies"] }));
    }
    if let Some(scheme) = order["scheme"].as_str() {
        let features = json!([{ "name": "prefers-color-scheme", "value": scheme }]);
        send(browser, "Emulation.setEmulatedMedia", json!({ "features": features }));
    }
    set_view(browser, &order["view"]);
    send(browser, "Page.addScriptToEvaluateOnNewDocument", json!({ "source": order["script"] }));
    session
}

/// Lays the page out for a screen of another width and draws it smaller, so a pane can show a full desktop page.
fn set_view(browser: &Browser, view: &Value) {
    if view.is_null() {
        send(browser, "Emulation.clearDeviceMetricsOverride", json!({}));
    } else {
        send(browser, "Emulation.setDeviceMetricsOverride", view.clone());
    }
}

/// The answer comes to `Session`.
fn ask_history(browser: Option<&mut Browser>) {
    if let Some(browser) = browser.cloned() {
        // Chromium notes a new page after it tells about it.
        post(move || send(&browser, "Page.getNavigationHistory", json!({})));
    }
}

fn send(browser: &Browser, method: &str, params: Value) {
    let Some(host) = browser.host() else { return };
    // Chromium drops a message with the number of one that still waits.
    static NUMBER: AtomicU32 = AtomicU32::new(1);
    let id = NUMBER.fetch_add(1, Ordering::Relaxed);
    let message = json!({ "id": id, "method": method, "params": params }).to_string();
    host.send_dev_tools_message(Some(message.as_bytes()));
}

wrap_dev_tools_message_observer! {
    struct Session { slot: u32, url: Arc<Mutex<Option<Value>>> }

    impl DevToolsMessageObserver {
        /// The process of the new page gets only the scripts that the empty page has confirmed, so the address waits.
        fn on_dev_tools_method_result(&self, browser: Option<&mut Browser>, _id: i32, _success: i32, result: Option<&[u8]>) {
            let Some(browser) = browser else { return };
            let result: Value = serde_json::from_slice(result.unwrap_or_default()).unwrap_or_default();
            // Only the answer about a new script has an identifier.
            if result.get("identifier").is_some()
                && let Some(url) = self.url.lock().ok().and_then(|mut url| url.take())
            {
                // Chromium does not take a message while it answers one.
                let browser = browser.clone();
                post(move || send(&browser, "Page.navigate", json!({ "url": url })));
            } else if let (Some(at), Some(entries)) = (result["currentIndex"].as_u64(), result["entries"].as_array()) {
                let (at, last) = (at as usize, entries.len().saturating_sub(1));
                // Back must not end on the empty page that was there before the first address.
                let empty = usize::from(result["entries"][0]["url"] == EMPTY);
                if empty == 1 && at == 1 && last == 1 {
                    let browser = browser.clone();
                    post(move || send(&browser, "Page.resetNavigationHistory", json!({})));
                }
                tell(json!({ "slot": self.slot, "back": at > empty, "forward": at < last }));
            }
        }
    }
}

fn post(f: impl FnOnce() + Send + 'static) {
    post_task(ThreadId::UI, Some(&mut Job::new(Arc::new(Mutex::new(Some(Box::new(f)))))));
}

type Work = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

wrap_task! {
    struct Job { work: Work }

    impl Task {
        fn execute(&self) {
            let work = self.work.lock().ok().and_then(|mut work| work.take());
            if let Some(work) = work {
                work();
            }
        }
    }
}

wrap_browser_view_delegate! {
    struct PaneView {}

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::ALLOY
        }
    }
}

wrap_window_delegate! {
    struct PaneWindow { slot: u32, order: Arc<Value>, view: RefCell<Option<BrowserView>> }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1280, height: 800 }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let view = self.view.borrow();
            let (Some(window), Some(view)) = (window, view.as_ref()) else { return };
            window.set_title(Some(&format!("{TITLE}{}", self.slot).as_str().into()));
            window.add_child_view(Some(&mut View::from(view)));
            window.show();
            if let Some(browser) = view.browser() {
                let session = load(self.slot, &browser, &self.order);
                PAGES.with_borrow_mut(|pages| pages.insert(self.slot, Page { window: window.clone(), browser, _session: session }));
            }
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            self.view.take();
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_resize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::ALLOY
        }    }
}

wrap_client! {
    struct Pane { slot: u32 }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(Screen::new(self.slot))
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(Menus::new())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(Load::new(self.slot))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(Life::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(Requests::new())
        }
    }
}

wrap_display_handler! {
    struct Screen { slot: u32 }

    impl DisplayHandler {
        fn on_address_change(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if let (Some(frame), Some(url)) = (frame, url)
                && frame.is_main() == 1
                && url.to_string() != EMPTY
            {
                tell(json!({ "slot": self.slot, "url": url.to_string() }));
                ask_history(browser);
            }
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: i32,
        ) -> i32 {
            let message = message.map(CefString::to_string).unwrap_or_default();
            if let Some(Ok(Value::Object(mut event))) = message.strip_prefix(SIGN).map(serde_json::from_str) {
                event.insert("slot".into(), self.slot.into());
                tell(event.into());
            }
            1
        }
    }
}

wrap_context_menu_handler! {
    struct Menus {}

    impl ContextMenuHandler {
        /// The menu of Chromium has nothing for a review. Pages still show their own.
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            menu: Option<&mut MenuModel>,
        ) {
            if let Some(menu) = menu {
                menu.clear();
            }
        }
    }
}

wrap_load_handler! {
    struct Load { slot: u32 }

    impl LoadHandler {
        fn on_loading_state_change(&self, browser: Option<&mut Browser>, is_loading: i32, _back: i32, _forward: i32) {
            tell(json!({ "slot": self.slot, "loading": is_loading == 1 }));
            ask_history(browser);
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            code: Errorcode,
            text: Option<&CefString>,
            _url: Option<&CefString>,
        ) {
            // A new address ends the old load, which is no error.
            if frame.is_some_and(|f| f.is_main() == 1) && code != Errorcode::ABORTED {
                tell(json!({ "slot": self.slot, "error": text.map(CefString::to_string) }));
            }
        }
    }
}

wrap_life_span_handler! {
    struct Life {}

    impl LifeSpanHandler {
        /// A link for a new tab opens in the same pane.
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            if let Some(main) = frame.and_then(|f| f.browser()).and_then(|b| b.main_frame()) {
                main.load_url(target_url);
            }
            1
        }
    }
}

wrap_request_handler! {
    struct Requests {}

    impl RequestHandler {
        /// Dev servers sign their own certificates. Every other site needs a real one.
        fn on_certificate_error(
            &self,
            _browser: Option<&mut Browser>,
            _error: Errorcode,
            url: Option<&CefString>,
            _info: Option<&mut Sslinfo>,
            callback: Option<&mut Callback>,
        ) -> i32 {
            let url = url.map(CefString::to_string).unwrap_or_default();
            let (true, Some(callback)) = (is_local(&url), callback) else { return 0 };
            callback.cont();
            1
        }
    }
}

fn is_local(url: &str) -> bool {
    let host = url.split("://").nth(1).unwrap_or_default().split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let name = if host.starts_with("[::1]") { "localhost" } else { host.split(':').next().unwrap_or_default() };
    name == "localhost" || name == "127.0.0.1" || name.ends_with(".localhost") || name.ends_with(".test")
}

#[cfg(test)]
mod tests {
    use super::is_local;

    #[test]
    fn only_dev_servers_may_sign_their_own_certificate() {
        for url in ["https://localhost:3000/a", "https://shop.test", "https://a.localhost/?b", "https://[::1]:8443/"] {
            assert!(is_local(url), "{url}");
        }
        for url in
            ["https://example.com", "https://localhost.example.com", "https://localhost@example.com/", "https://test/"]
        {
            assert!(!is_local(url), "{url}");
        }
    }
}
