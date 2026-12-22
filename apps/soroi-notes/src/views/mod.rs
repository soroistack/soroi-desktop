pub mod page;
pub mod palette;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod when;

use eframe::egui::{Align2, CornerRadius, CursorIcon, Response, Sense, Ui, vec2};

use crate::plan::Plan;
use crate::theme::{Theme, W, motion, parts};

/// What a view asks the app to do after drawing, so views never hold two borrows of the app.
pub enum Action {
    Open(String),
    NewPage,
    /// Creates a page with this title and opens it.
    NewTitled(String),
    Settings,
    ToggleTheme(eframe::egui::Rect),
    Search,
    PickImage,
    Share(String, bool),
    Delete(String),
    OpenWeb(String),
    /// Sets the date, reminder and task state of a page.
    Plan(String, Plan),
    /// Goes from the open page to the page list in a narrow window.
    List,
    /// Shows every planned page in the sidebar, or the first few.
    AllPlanned,
    /// Opens or closes the date menu under this rect.
    When(eframe::egui::Rect),
    CreateLinked(String),
    LoadImage(String),
}

/// The filled call-to-action button, in iris.
pub fn primary_button(ui: &mut Ui, t: &Theme, label: &str, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill = t.iris.lerp_to_gamma(t.text, 0.12 * hover);
    ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
    let ink = if t.dark { t.base } else { t.surface };
    parts::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, label, W::SemiBold, 13.5, ink);
    resp
}

/// A small key hint like "Ctrl K".
pub fn kbd(ui: &Ui, t: &Theme, right_center: eframe::egui::Pos2, keys: &str) {
    let p = ui.painter();
    let size = parts::text_size(p, keys, W::Medium, 10.5);
    let rect = eframe::egui::Rect::from_min_size(right_center - vec2(size.x + 10.0, 9.0), vec2(size.x + 10.0, 18.0));
    p.rect_filled(rect, CornerRadius::same(5), t.hl_low.lerp_to_gamma(t.overlay, 0.5));
    parts::text(p, rect.center(), Align2::CENTER_CENTER, keys, W::Medium, 10.5, t.muted);
}

/// "Ctrl" on Linux, "⌘" on macOS.
pub fn mod_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" }
}
