//! The pages of Rove, like rove://settings, and the answers for the extension that draws them.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use cef::*;
use serde_json::{Value, json};

use crate::{apps, browser, extension, plain, search, settings, tabs, theme};

pub const SCHEME: &str = "rove";
const PAGES: [(&str, &str); 4] =
    [("settings", "Settings"), ("extensions", "Extensions"), ("history", "History"), ("downloads", "Downloads")];
/// The extension talks to the app on this host. The browser answers it itself, so nothing leaves the computer.
const APP_HOST: &str = "rove.internal";

pub fn register(registrar: Option<&mut SchemeRegistrar>) {
    // Isolated: a website cannot link to these pages or show them in a frame.
    let options =
        SchemeOptions::STANDARD.get_raw() | SchemeOptions::SECURE.get_raw() | SchemeOptions::DISPLAY_ISOLATED.get_raw();
    if let Some(registrar) = registrar {
        registrar.add_custom_scheme(Some(&SCHEME.into()), options as i32);
    }
}

pub fn serve() {
    register_scheme_handler_factory(Some(&"https".into()), Some(&APP_HOST.into()), Some(&mut Answers::new()));
    register_scheme_handler_factory(Some(&SCHEME.into()), None, Some(&mut Pages::new()));
}

/// Where a page of Chromium goes instead.
pub enum Instead {
    Page(String),
    /// Rove has no such page. It opens in a window without an address.
    Plain,
}

pub fn instead_of(url: &str) -> Option<Instead> {
    if let Some((name, _)) =
        PAGES.iter().find(|(name, _)| search::is_search_for(url, &format!("{SCHEME}%3A%2F%2F{name}")))
    {
        return Some(Instead::Page(format!("{SCHEME}://{name}")));
    }
    let page = url.strip_prefix("chrome://")?;
    let (name, rest) = page.split_once(['/', '?', '#']).unwrap_or((page, ""));
    match name {
        "newtab" | "new-tab-page" | "new-tab-page-third-party" | "print" => None,
        "help" => Some(Instead::Page("rove://settings".into())),
        _ if rest.is_empty() && PAGES.iter().any(|(own, _)| *own == name) => {
            Some(Instead::Page(format!("{SCHEME}://{name}")))
        }
        _ => Some(Instead::Plain),
    }
}

/// The extension has the rights to change settings, so its page is in a frame. The address stays short.
fn page(name: &str) -> Option<String> {
    let (_, title) = PAGES.iter().find(|(own, _)| *own == name)?;
    let id = extension::ID;
    let colors = browser::palette().map(theme::css).unwrap_or_default();
    Some(format!(
        "<!doctype html><html lang=en><meta charset=utf-8><title>{title}</title>\
         <link rel=icon href=\"chrome-extension://{id}/icon-32.png\">\
         <style>:root{{color-scheme:light dark;--base:light-dark(#fdf8fb,#1d1a21);background:var(--base)}}{colors}\
         body{{margin:0}}iframe{{display:block;width:100%;height:100vh;border:0}}</style>\
         <iframe src=\"chrome-extension://{id}/{name}.html\" title=\"{title}\" allow=\"clipboard-write\"></iframe>"
    ))
}

/// Runs on the UI thread.
fn answer(path: &str) -> Value {
    let parts: Vec<&str> = path.split('/').collect();
    match parts[..] {
        ["ai-tabs"] => return json!(tabs::take_new_ai_tabs()),
        ["ready"] => browser::open_pages(),
        ["connect", app] => browser::connect_app(if app == "claude" { "Claude Code" } else { "Other app" }),
        ["disconnect", key] => browser::disconnect_app(key),
        ["set", "vertical_tabs", on] => browser::set_preference("vertical_tabs.enabled", &json!(on == "true")),
        ["set", "crash_reports", on] => settings::set_crash_reports(on == "true"),
        ["set", "search", name] => search::choose(name),
        ["side-tabs", target] => browser::toggle_side_tabs(target.into()),
        ["settings"] => browser::open_tab("rove://settings", false),
        ["more"] => plain::open("chrome://settings/privacy"),
        ["extension", id] => plain::open(&format!("chrome://extensions/?id={id}")),
        _ => {}
    }
    let apps = apps::list().into_iter();
    let apps = apps.map(|app| json!({ "key": app.key, "name": app.name, "connected": app.connected }));
    json!({
        "apps": apps.collect::<Vec<_>>(),
        "mcp": browser::mcp_command(),
        "vertical_tabs": browser::preference("vertical_tabs.enabled").is_some_and(|v| v.bool() == 1),
        "crash_reports": settings::crash_reports(),
        "search": search::chosen(),
        "lists_ready": browser::lists_ready(),
        "sample": browser::sample(),
        "started": browser::started(),
        "space": browser::space(),
    })
}

wrap_scheme_handler_factory! {
    struct Pages {}

    impl SchemeHandlerFactory {
        fn create(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _scheme: Option<&CefString>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let url = tabs::text(&request?.url());
            let name = url.split_once("://")?.1.trim_end_matches('/').to_string();
            Some(Reply::new(Source::Page(name), Arc::default(), Rc::default()))
        }
    }
}

wrap_scheme_handler_factory! {
    struct Answers {}

    impl SchemeHandlerFactory {
        fn create(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _scheme: Option<&CefString>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let request = request?;
            let token = tabs::text(&request.header_by_name(Some(&"x-token".into())));
            let url = tabs::text(&request.url());
            let path = url.split_once(APP_HOST)?.1.trim_start_matches('/').to_string();
            let source = if token == browser::token() { Source::Answer(path) } else { Source::Nothing };
            Some(Reply::new(source, Arc::default(), Rc::default()))
        }
    }
}

#[derive(Clone)]
enum Source {
    Page(String),
    Answer(String),
    /// The request for an answer does not come from the extension.
    Nothing,
}

wrap_resource_handler! {
    struct Reply {
        source: Source,
        body: Arc<Mutex<Vec<u8>>>,
        sent: Rc<Cell<usize>>,
    }

    impl ResourceHandler {
        fn open(&self, _request: Option<&mut Request>, handled: Option<&mut i32>, callback: Option<&mut Callback>) -> i32 {
            let (Some(handled), Some(callback)) = (handled, callback) else { return 0 };
            match self.source.clone() {
                Source::Nothing => return 0,
                Source::Page(name) => {
                    let Some(page) = page(&name) else { return 0 };
                    *handled = 1;
                    *self.body.lock().unwrap() = page.into_bytes();
                }
                Source::Answer(path) => {
                    *handled = 0;
                    let (body, callback) = (self.body.clone(), callback.clone());
                    tabs::post(move || {
                        *body.lock().unwrap() = answer(&path).to_string().into_bytes();
                        callback.cont();
                    });
                }
            }
            1
        }

        fn response_headers(&self, response: Option<&mut Response>, length: Option<&mut i64>, _to: Option<&mut CefString>) {
            if let (Some(response), Some(length)) = (response, length) {
                let is_page = matches!(self.source, Source::Page(_));
                response.set_status(200);
                response.set_mime_type(Some(&if is_page { "text/html" } else { "application/json" }.into()));
                let extension = format!("chrome-extension://{}", extension::ID);
                let name = "Access-Control-Allow-Origin";
                response.set_header_by_name(Some(&name.into()), Some(&extension.as_str().into()), 1);
                *length = self.body.lock().unwrap().len() as i64;
            }
        }

        fn read(&self, out: *mut u8, size: i32, read: Option<&mut i32>, _callback: Option<&mut ResourceReadCallback>) -> i32 {
            let body = self.body.lock().unwrap();
            let rest = &body[self.sent.get()..];
            let part = &rest[..rest.len().min(size as usize)];
            unsafe { std::ptr::copy_nonoverlapping(part.as_ptr(), out, part.len()) };
            self.sent.set(self.sent.get() + part.len());
            if let Some(read) = read {
                *read = part.len() as i32;
            }
            (!part.is_empty()).into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_pages_never_show_their_address() {
        assert!(instead_of("chrome://newtab/").is_none());
        assert!(instead_of("https://err.ee").is_none());
        let typed = "https://duckduckgo.com/?q=rove%3A%2F%2Fhistory";
        assert!(matches!(instead_of(typed), Some(Instead::Page(p)) if p == "rove://history"));
        assert!(matches!(instead_of("chrome://settings/"), Some(Instead::Page(p)) if p == "rove://settings"));
        assert!(matches!(instead_of("chrome://settings/content"), Some(Instead::Plain)));
        assert!(matches!(instead_of("chrome://extensions/?id=a"), Some(Instead::Plain)));
        assert!(matches!(instead_of("chrome://flags"), Some(Instead::Plain)));
    }
}
