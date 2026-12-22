use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Modifiers, Response, RichText,
    Sense, Stroke, TextEdit, Ui, epaint::PathShape, vec2,
};
use soroi_desktop_theme::{Theme, W, font, layout, motion};

#[derive(Default)]
enum State {
    #[default]
    Writing,
    Sending(Receiver<Result<(), String>>),
    Sent,
    Failed(String),
}

/// The "Report a bug" dialog: what went wrong, an optional e-mail for an answer, and Send.
/// Keep one in the app and call [`BugDialog::show`] every frame.
#[derive(Default)]
pub struct BugDialog {
    open: bool,
    message: String,
    email: String,
    state: State,
    focus: bool,
}

impl BugDialog {
    pub fn open(&mut self) {
        self.open = true;
        self.focus = true;
        if matches!(self.state, State::Sent | State::Failed(_)) {
            self.state = State::Writing;
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn send(&mut self) {
        let report = soroi_errors::Report {
            message: self.message.trim().to_string(),
            email: Some(self.email.trim().to_string()).filter(|e| !e.is_empty()),
        };
        let (tx, rx) = channel();
        // The request can take seconds on a slow network, so it must not block the window.
        std::thread::spawn(move || {
            let _ = tx.send(soroi_errors::send_report(report).map_err(|e| e.to_string()));
        });
        self.state = State::Sending(rx);
    }

    pub fn show(&mut self, ctx: &egui::Context, t: &Theme) {
        if let State::Sending(rx) = &self.state {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    self.state = State::Sent;
                    self.message.clear();
                }
                Ok(Err(e)) => self.state = State::Failed(e),
                Err(TryRecvError::Disconnected) => self.state = State::Failed("The report was not sent.".into()),
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        if !self.open {
            return;
        }
        let mut close = false;
        let mut send = false;
        let modal = egui::Modal::new(Id::unique("soroi-report-bug"))
            .backdrop_color(t.shade(110))
            .frame(Frame::NONE.fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()))
            .show(ctx, |ui| {
                ui.set_width(layout::dialog_width(ctx, 420.0));
                ui.spacing_mut().item_spacing.y = 6.0;
                if matches!(self.state, State::Sent) {
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        check_badge(ui, t);
                        ui.add_space(10.0);
                        ui.label(RichText::new("Report sent").font(font(W::SemiBold, 16.0)).color(t.text));
                        let text = "Thank you. The Soroi team got your report.";
                        ui.label(RichText::new(text).font(font(W::Regular, 13.0)).color(t.subtle));
                        ui.add_space(16.0);
                        if button(ui, t, "Close", true, true).clicked() {
                            close = true;
                        }
                    });
                    return;
                }
                ui.label(RichText::new("Report a bug").font(font(W::SemiBold, 16.0)).color(t.text));
                let intro = "What did you do, and what went wrong? The app version goes with the report.";
                ui.label(RichText::new(intro).font(font(W::Regular, 13.0)).color(t.subtle));
                ui.add_space(6.0);
                let sending = matches!(self.state, State::Sending(_));
                let message = field(ui, t, &mut self.message, "What happened", 6, !sending);
                if std::mem::take(&mut self.focus) {
                    message.request_focus();
                }
                ui.add_space(4.0);
                ui.label(RichText::new("E-mail, if you want an answer").font(font(W::Medium, 12.0)).color(t.muted));
                field(ui, t, &mut self.email, "you@example.com", 1, !sending);
                if let State::Failed(e) = &self.state {
                    let text = format!("Not sent: {e}");
                    ui.label(RichText::new(text).font(font(W::Medium, 12.0)).color(t.readable(t.love, t.surface)));
                }
                ui.add_space(10.0);
                let ready = !sending && !self.message.trim().is_empty();
                // A fixed row height. A plain right-to-left layout takes all free height, and the modal then never shrinks.
                let row = vec2(ui.available_width(), 32.0);
                ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                    let label = if sending { "Sending\u{2026}" } else { "Send" };
                    if button(ui, t, label, true, ready).clicked() {
                        send = true;
                    }
                    if button(ui, t, "Cancel", false, true).clicked() {
                        close = true;
                    }
                });
                if ready && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)) {
                    send = true;
                }
            });
        if modal.should_close() {
            close = true;
        }
        if send {
            self.send();
        }
        if close {
            self.open = false;
        }
    }
}

fn check_badge(ui: &mut Ui, t: &Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    p.circle_filled(c, 22.0, Theme::tint(t.foam, 0.18));
    let stroke = Stroke::new(2.5, t.readable(t.foam, t.surface));
    let points = vec![c + vec2(-8.0, 0.5), c + vec2(-2.5, 6.0), c + vec2(8.5, -5.5)];
    p.add(PathShape::line(points, stroke));
}

fn field(ui: &mut Ui, t: &Theme, text: &mut String, hint: &str, rows: usize, enabled: bool) -> Response {
    let id = Id::unique(("soroi-report-field", hint));
    let focused = ui.memory(|m| m.has_focus(id));
    let fill = if focused { t.overlay } else { t.base };
    let edit = if rows > 1 { TextEdit::multiline(text) } else { TextEdit::singleline(text) };
    let edit = edit
        .id(id)
        .desired_rows(rows)
        .desired_width(f32::INFINITY)
        .hint_text(RichText::new(hint).color(t.muted))
        .font(font(W::Regular, 13.0))
        .text_color(t.text)
        .interactive(enabled)
        .frame(Frame::NONE.fill(fill).corner_radius(8).inner_margin(Margin::symmetric(10, 8)));
    ui.add(edit)
}

fn button(ui: &mut Ui, t: &Theme, label: &str, primary: bool, enabled: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), font(W::SemiBold, 13.0), t.text);
    let size = vec2(galley.size().x + 28.0, 32.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), enabled && resp.hovered());
    let (fill, color) = if primary {
        let fill = t.iris.gamma_multiply(if enabled { 0.9 + 0.1 * hover } else { 0.4 });
        (fill, t.on_accent(t.iris))
    } else {
        (t.hl_med.gamma_multiply(0.3 + 0.5 * hover), t.text)
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), fill);
    p.text(rect.center(), Align2::CENTER_CENTER, label, font(W::SemiBold, 13.0), color);
    resp
}
