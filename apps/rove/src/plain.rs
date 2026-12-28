//! A window without tabs and address, for the pages of Chromium that Rove has no page for.

use std::cell::RefCell;

use cef::*;
use serde_json::json;

use crate::trim;

const SIZE: Size = Size { width: 1100, height: 800 };

thread_local! {
    static OPEN: RefCell<Vec<Window>> = const { RefCell::new(Vec::new()) };
}

/// Chromium does not quit while one of these is open.
pub fn close_all() {
    for window in OPEN.take() {
        window.close();
    }
}

pub fn open(url: &str) {
    // It would show the address of a link.
    let settings = BrowserSettings { chrome_status_bubble: State::DISABLED, ..Default::default() };
    let view =
        browser_view_create(Some(&mut Page::new()), None, Some(&settings), None, None, Some(&mut PageView::new()));
    let window = window_create_top_level(Some(&mut Plain::new(url.to_string(), RefCell::new(view))));
    OPEN.with_borrow_mut(|open| {
        open.retain(|window| window.is_closed() == 0);
        open.extend(window);
    });
}

fn load(browser: &Browser, url: &str) {
    let (Some(host), Some(frame)) = (browser.host(), browser.main_frame()) else { return };
    let script = json!({ "source": include_str!("page/plain.js") });
    for (id, method, params) in [(1, "Page.enable", json!({})), (2, "Page.addScriptToEvaluateOnNewDocument", script)] {
        let message = json!({ "id": id, "method": method, "params": params }).to_string();
        host.send_dev_tools_message(Some(message.as_bytes()));
    }
    frame.load_url(Some(&url.into()));
}

wrap_client! {
    struct Page {}

    impl Client {
        fn command_handler(&self) -> Option<CommandHandler> {
            Some(trim::Commands::new())
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(trim::Menus::new())
        }
    }
}

wrap_browser_view_delegate! {
    struct PageView {}

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn chrome_toolbar_type(&self, _view: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NONE
        }

        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }
    }
}

wrap_window_delegate! {
    struct Plain { url: String, view: RefCell<Option<BrowserView>> }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            SIZE
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let view = self.view.borrow();
            let (Some(window), Some(view)) = (window, view.as_ref()) else { return };
            window.add_child_view(Some(&mut View::from(view)));
            window.set_title(Some(&"Rove".into()));
            window.show();
            if let Some(browser) = view.browser() {
                load(&browser, &self.url);
            }
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            self.view.take();
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            let host = self.view.borrow().as_ref().and_then(|v| v.browser()).and_then(|b| b.host());
            host.map_or(1, |h| h.try_close_browser())
        }

        fn can_resize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }

        fn linux_window_properties(
            &self,
            _window: Option<&mut Window>,
            properties: Option<&mut LinuxWindowProperties>,
        ) -> i32 {
            if let Some(properties) = properties {
                properties.wayland_app_id = "rove".into();
                properties.wm_class_class = "rove".into();
                properties.wm_class_name = "rove".into();
            }
            1
        }
    }
}
