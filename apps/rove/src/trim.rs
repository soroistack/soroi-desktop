//! Takes away what Rove does not need from Chromium: bookmarks, profiles, the services of Google, side features.

use std::collections::HashSet;
use std::sync::LazyLock;

use cef::*;
use serde_json::{Value, json};

use crate::browser;

/// The menu at the top right has only these.
const MENU: [&str; 23] = [
    "IDC_NEW_TAB",
    "IDC_NEW_WINDOW",
    "IDC_NEW_INCOGNITO_WINDOW",
    "IDC_RECENT_TABS_MENU",
    "IDC_SHOW_HISTORY",
    "IDC_RESTORE_TAB",
    "IDC_OPEN_RECENT_TAB",
    "IDC_SHOW_DOWNLOADS",
    "IDC_EXTENSIONS_SUBMENU",
    "IDC_EXTENSIONS_SUBMENU_MANAGE_EXTENSIONS",
    "IDC_EXTENSIONS_SUBMENU_VISIT_CHROME_WEB_STORE",
    "IDC_ZOOM_MENU",
    "IDC_ZOOM_MINUS",
    "IDC_ZOOM_NORMAL",
    "IDC_ZOOM_PLUS",
    "IDC_FULLSCREEN",
    "IDC_FIND",
    "IDC_PRINT",
    "IDC_MORE_TOOLS_MENU",
    "IDC_DEV_TOOLS",
    "IDC_TASK_MANAGER_APP_MENU",
    "IDC_OPTIONS",
    "IDC_EXIT",
];

/// Menus and shortcuts that open a page of Rove.
const PAGES: [(&str, &str); 8] = [
    ("IDC_OPTIONS", "rove://settings"),
    ("IDC_ABOUT", "rove://settings"),
    ("IDC_CLEAR_BROWSING_DATA", "rove://settings"),
    ("IDC_SHOW_HISTORY", "rove://history"),
    ("IDC_SHOW_DOWNLOADS", "rove://downloads"),
    ("IDC_MANAGE_EXTENSIONS", "rove://extensions"),
    ("IDC_EXTENSIONS_SUBMENU_MANAGE_EXTENSIONS", "rove://extensions"),
    ("IDC_FIND_EXTENSIONS", "rove://extensions"),
];

/// Shortcuts and menus of tabs that do nothing.
const OFF: [&str; 14] = [
    "IDC_BOOKMARK_THIS_TAB",
    "IDC_BOOKMARK_ALL_TABS",
    "IDC_SHOW_BOOKMARK_BAR",
    "IDC_SHOW_BOOKMARK_MANAGER",
    "IDC_SHOW_BOOKMARK_SIDE_PANEL",
    "IDC_FOCUS_BOOKMARKS",
    "IDC_READING_LIST_MENU_ADD_TAB",
    "IDC_SHOW_AVATAR_MENU",
    "IDC_SHOW_PASSWORD_MANAGER",
    "IDC_FEEDBACK",
    "IDC_HELP_PAGE_VIA_KEYBOARD",
    "IDC_HELP_PAGE_VIA_MENU",
    "IDC_SEND_TAB_TO_SELF",
    "IDC_OPEN_GLIC",
];

/// Taken out of the menu of the right mouse button.
const CONTEXT_MENU: [&str; 36] = [
    "IDC_SEND_TAB_TO_SELF",
    "IDC_QRCODE_GENERATOR",
    "IDC_ROUTE_MEDIA",
    "IDC_SHOW_READING_MODE_SIDE_PANEL",
    "IDC_CONTENT_CONTEXT_ACCESSIBILITY_LABELS",
    "IDC_CONTENT_CONTEXT_ADD_LINK_TO_READING_LIST",
    "IDC_CONTENT_CONTEXT_ASK_GOOGLE_ABOUT_THIS_PAGE",
    "IDC_CONTENT_CONTEXT_AUTOFILL_FALLBACK_AT_MEMORY",
    "IDC_CONTENT_CONTEXT_AUTOFILL_FALLBACK_PASSWORDS_IMPORT_PASSWORDS",
    "IDC_CONTENT_CONTEXT_AUTOFILL_FALLBACK_PASSWORDS_SELECT_PASSWORD",
    "IDC_CONTENT_CONTEXT_AUTOFILL_FALLBACK_PASSWORDS_SUGGEST_PASSWORD",
    "IDC_CONTENT_CONTEXT_AUTOFILL_FEEDBACK",
    "IDC_CONTENT_CONTEXT_CONTEXTUAL_TASKS_SUBMENU",
    "IDC_CONTENT_CONTEXT_COPYLINKTOTEXT",
    "IDC_CONTENT_CONTEXT_GENERATEPASSWORD",
    "IDC_CONTENT_CONTEXT_GENERATE_QR_CODE",
    "IDC_CONTENT_CONTEXT_GLIC",
    "IDC_CONTENT_CONTEXT_GLICSHAREIMAGE",
    "IDC_CONTENT_CONTEXT_LANGUAGE_SETTINGS",
    "IDC_CONTENT_CONTEXT_LENS_OVERLAY",
    "IDC_CONTENT_CONTEXT_LENS_REGION_SEARCH",
    "IDC_CONTENT_CONTEXT_LISTEN_TO_THIS_PAGE",
    "IDC_CONTENT_CONTEXT_OPENLINKBOOKMARKAPP",
    "IDC_CONTENT_CONTEXT_OPENLINKINPROFILE",
    "IDC_CONTENT_CONTEXT_OPEN_IN_READING_MODE",
    "IDC_CONTENT_CONTEXT_PARTIAL_TRANSLATE",
    "IDC_CONTENT_CONTEXT_SAVE_TO_MEMORY_BANKS",
    "IDC_CONTENT_CONTEXT_SEARCHLENSFORIMAGE",
    "IDC_CONTENT_CONTEXT_SEARCHLENSFORVIDEOFRAME",
    "IDC_CONTENT_CONTEXT_SEARCHWEBFORIMAGE",
    "IDC_CONTENT_CONTEXT_SEARCHWEBFORVIDEOFRAME",
    "IDC_CONTENT_CONTEXT_SHARING_SUBMENU",
    "IDC_CONTENT_CONTEXT_SHOWALLSAVEDPASSWORDS",
    "IDC_CONTENT_CONTEXT_TRANSLATE",
    "IDC_CONTENT_CONTEXT_WEB_REGION_SEARCH",
    "IDC_WRITING_DIRECTION_MENU",
];

fn ids(names: &[&str]) -> HashSet<i32> {
    names.iter().map(|name| id(name)).collect()
}

/// The numbers of the commands change between versions of Chromium, the names do not.
fn id(name: &str) -> i32 {
    let name = std::ffi::CString::new(name).expect("a command name has no zero byte");
    unsafe { sys::cef_id_for_command_id_name(name.as_ptr()) }
}

wrap_command_handler! {
    pub struct Commands {}

    impl CommandHandler {
        fn on_chrome_command(&self, browser: Option<&mut Browser>, command: i32, _how: WindowOpenDisposition) -> i32 {
            static OFF_IDS: LazyLock<HashSet<i32>> = LazyLock::new(|| ids(&OFF));
            if let Some((_, page)) = PAGES.iter().find(|(name, _)| id(name) == command) {
                match browser {
                    Some(browser) => browser::open_page(browser.identifier(), page),
                    None => browser::open_tab(page, false),
                }
                return 1;
            }
            OFF_IDS.contains(&command).into()
        }

        fn is_chrome_app_menu_item_visible(&self, _browser: Option<&mut Browser>, command: i32) -> i32 {
            static MENU_IDS: LazyLock<HashSet<i32>> = LazyLock::new(|| ids(&MENU));
            static LAST_NAMED: LazyLock<i32> = LazyLock::new(|| id("IDC_EDIT_MENU"));
            // Closed tabs and titles have no names. Chromium counts these rows, and crashes when one is gone.
            let has_no_name = command < 0 || command > *LAST_NAMED;
            (has_no_name || MENU_IDS.contains(&command)).into()
        }

        fn is_chrome_app_menu_item_enabled(&self, _browser: Option<&mut Browser>, _command: i32) -> i32 {
            1
        }

        fn is_chrome_page_action_icon_visible(&self, icon: ChromePageActionIconType) -> i32 {
            let shown = [
                ChromePageActionIconType::FIND,
                ChromePageActionIconType::ZOOM,
                ChromePageActionIconType::FILE_SYSTEM_ACCESS,
            ];
            shown.contains(&icon).into()
        }

        fn is_chrome_toolbar_button_visible(&self, _button: ChromeToolbarButtonType) -> i32 {
            0
        }
    }
}

wrap_context_menu_handler! {
    pub struct Menus {}

    impl ContextMenuHandler {
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            menu: Option<&mut MenuModel>,
        ) {
            let Some(menu) = menu else { return };
            for name in CONTEXT_MENU {
                menu.remove(id(name));
            }
            let is_line = |at: usize| menu.type_at(at) == MenuItemType::SEPARATOR;
            for at in (0..menu.count()).rev() {
                if is_line(at) && (at == 0 || at + 1 == menu.count() || is_line(at - 1)) {
                    menu.remove_at(at);
                }
            }
        }
    }
}

/// Set at each start, because a new version of Chromium can bring new ones.
pub fn preferences() -> Vec<(&'static str, Value)> {
    vec![
        ("bookmark_bar.show_on_all_tabs", json!(false)),
        ("bookmarks.editing_enabled", json!(false)),
        ("signin.allowed", json!(false)),
        ("signin.allowed_on_next_startup", json!(false)),
        // The person picks a password manager. Rove saves no passwords, addresses or cards.
        ("credentials_enable_service", json!(false)),
        ("credentials_enable_autosignin", json!(false)),
        ("autofill.profile_enabled", json!(false)),
        ("autofill.credit_card_enabled", json!(false)),
        // These ask servers of Google.
        ("profile.password_manager_leak_detection", json!(false)),
        ("translate.enabled", json!(false)),
        ("search.suggest_enabled", json!(false)),
        ("alternate_error_pages.enabled", json!(false)),
        ("safebrowsing.enabled", json!(false)),
        ("safebrowsing.enhanced", json!(false)),
        ("safebrowsing.scout_reporting_enabled", json!(false)),
        ("spellcheck.use_spelling_service", json!(false)),
        ("url_keyed_anonymized_data_collection.enabled", json!(false)),
        ("privacy_sandbox.m1.topics_enabled", json!(false)),
        ("privacy_sandbox.m1.fledge_enabled", json!(false)),
        ("privacy_sandbox.m1.ad_measurement_enabled", json!(false)),
        ("media_router.enable_media_router", json!(false)),
        // 1 turns the AI helpers of Google off.
        ("browser.gemini_settings", json!(1)),
        ("omnibox.ai_mode_settings", json!(1)),
        ("lens.policy.lens_overlay_settings", json!(1)),
        ("devtools.gen_ai_settings", json!(1)),
        ("glic.pinned_to_tabstrip", json!(false)),
        ("side_panel.google_search_side_panel_enabled", json!(false)),
        ("tab_search.pinned_to_tabstrip", json!(false)),
        ("everything_menu.pinned_to_tabstrip", json!(false)),
        ("toolbar.pinned_actions", json!([])),
        ("ntp_footer.settings.extension_attribution", json!(false)),
    ]
}

pub fn apply() {
    for (name, value) in preferences() {
        browser::set_preference(name, &value);
    }
    // Chromium asks a server of Google for the time.
    browser::set_app_preference("network_time.network_time_queries_enabled", &json!(false));
}
