pub mod body;
pub mod channel;
pub mod composer;
pub mod connect;
pub mod list;
pub mod message;
pub mod pages;
pub mod palette;
pub mod personal;
pub mod picker;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod spaces;
pub mod viewer;

use eframe::egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Order, Rect, Response, Sense, Ui, pos2, vec2};

use crate::model::{Ask, Attachment};
use crate::theme::{Theme, W, motion, parts};

/// Where a picked emoji goes.
#[derive(Clone)]
pub enum PickFor {
    Message(String),
    Composer(String),
}

/// What a view asks the app to do after drawing, so views never hold two borrows of the app.
pub enum Action {
    Open(String),
    Thread(String),
    CloseThread,
    /// A message in Activity: the channel and the thread.
    Notice(String, Option<String>),
    Activity,
    Browse,
    Jump,
    NewDirect,
    NewRoom,
    Create(String, String),
    Join(String),
    Leave(String),
    Spaces(Rect),
    Space(String),
    SignInAgain,
    Ask(String),
    Withdraw(String),
    Answer(Ask, bool),
    Quote(String),
    Settings,
    ThemeMenu(Rect),
    Shortcuts,
    ToggleSidebar,
    Send(String),
    Retry(String),
    Discard(String),
    /// Asks for files for this composer.
    Attach(String),
    /// Opens the emoji picker next to the rect.
    Pick(PickFor, Rect),
    Picked(PickFor, String),
    React(String, String),
    Edit(String),
    Delete(String),
    DeleteNow(String),
    Copy(String),
    /// Moves the keyboard to another message, up or down.
    Cursor(bool),
    /// The keyboard went back to a composer.
    Writing,
    Older,
    Link(String),
    Person(String),
    /// Pictures of a message, and the one to show.
    Show(Vec<Attachment>, usize),
    /// Opens a file, or saves it.
    File(Attachment, bool),
    Close,
}

/// The filled call-to-action button, in iris.
pub fn primary_button(ui: &mut Ui, t: &Theme, label: &str, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill = t.iris.lerp_to_gamma(t.text, 0.12 * hover);
    ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
    parts::text(
        ui.painter(),
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        W::SemiBold,
        13.5,
        t.on_accent(fill),
    );
    resp
}

/// A small key hint like "Ctrl K".
pub fn kbd(ui: &Ui, t: &Theme, right_center: eframe::egui::Pos2, keys: &str) {
    let p = ui.painter();
    let size = parts::text_size(p, keys, W::Medium, 10.5);
    let rect = Rect::from_min_size(right_center - vec2(size.x + 10.0, 9.0), vec2(size.x + 10.0, 18.0));
    p.rect_filled(rect, CornerRadius::same(5), t.hl_low.lerp_to_gamma(t.overlay, 0.5));
    parts::text(p, rect.center(), Align2::CENTER_CENTER, keys, W::Medium, 10.5, t.muted);
}

/// "Ctrl" on Linux, "⌘" on macOS.
pub fn mod_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" }
}

/// Text that wraps in the width that is left.
pub fn line(ui: &mut Ui, s: &str, w: W, size: f32, c: Color32) {
    let width = ui.available_width();
    let galley = ui.fonts_mut(|f| f.layout(s.to_string(), crate::theme::font(w, size), c, width));
    let (r, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    ui.painter().galley(r.min, galley, c);
}

/// A panel over a dimmed window. A click outside closes it.
pub fn dialog(ui: &Ui, t: &Theme, id: &str, width: f32, actions: &mut Vec<Action>, add: impl FnOnce(&mut Ui, &mut Vec<Action>)) {
    let ctx = ui.ctx();
    let screen = ctx.content_rect();
    eframe::egui::Area::new(Id::unique(("shade", id)))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, 0.0, t.shade(120));
            if resp.clicked() {
                actions.push(Action::Close);
            }
        });
    let w = width.min(screen.width() - 32.0);
    let top = (screen.height() * 0.12).clamp(16.0, 96.0);
    eframe::egui::Area::new(Id::unique(("dialog", id)))
        .order(Order::Foreground)
        .fixed_pos(pos2(screen.center().x - w / 2.0, screen.min.y + top))
        .show(ctx, |ui| {
            ui.set_max_height(screen.height() - top - 16.0);
            parts::float_frame(t).inner_margin(20).show(ui, |ui| {
                ui.set_width(w - 40.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
                add(ui, actions);
            });
        });
}

/// A one-line text field on the base color.
pub fn field(ui: &mut Ui, t: &Theme, id: Id, value: &mut String, hint: &str, mono: bool) -> Response {
    let f = crate::theme::font(if mono { W::Mono } else { W::Regular }, if mono { 12.5 } else { 13.5 });
    eframe::egui::Frame::NONE
        .fill(t.base)
        .stroke(eframe::egui::Stroke::new(1.0, t.hl_med))
        .corner_radius(9)
        .inner_margin(eframe::egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.add(
                eframe::egui::TextEdit::singleline(value)
                    .id(id)
                    .frame(eframe::egui::Frame::NONE)
                    .margin(eframe::egui::Vec2::ZERO)
                    .font(f)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner
}
