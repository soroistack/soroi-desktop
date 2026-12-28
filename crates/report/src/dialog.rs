use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Modifiers, Response, RichText,
    Sense, Stroke, TextEdit, Ui, epaint::PathShape, vec2,
};
use soroi_desktop_theme::{Theme, W, font, layout, motion};

use crate::feedback::{self, Context, Feedback, Kind};

#[derive(Default)]
enum State {
    #[default]
    Writing,
    Sending(Receiver<Result<(), String>>),
    Sent,
    Failed(String),
}

struct Texts {
    title: &'static str,
    question: &'static str,
    hint: &'static str,
    sent: &'static str,
    thanks: &'static str,
}

const BUG: Texts = Texts {
    title: "Report a bug",
    question: "What went wrong?",
    hint: "What did you do, what did you expect, and what happened?",
    sent: "Report sent",
    thanks: "Thank you. The Soroi team got your report.",
};

const IDEA: Texts = Texts {
    title: "Share an idea",
    question: "What should change?",
    hint: "What do you want to do, and what is in the way today?",
    sent: "Idea sent",
    thanks: "Thank you. The Soroi team got your idea.",
};

/// The "Send feedback" dialog: a bug or an idea, an optional e-mail for an answer, what goes with it, and Send.
/// Keep one in the app and call [`BugDialog::show`] every frame.
#[derive(Default)]
pub struct BugDialog {
    open: bool,
    feedback: Feedback,
    context: Option<Context>,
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
        self.context = Some(Context::now());
        if self.feedback.message.is_empty()
            && let Some(draft) = feedback::load_draft()
        {
            self.feedback = draft;
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn send(&mut self) {
        let Some(context) = self.context.clone() else { return };
        feedback::save_draft(&self.feedback);
        let feedback = Feedback {
            kind: self.feedback.kind,
            message: self.feedback.message.trim().into(),
            email: self.feedback.email.trim().into(),
        };
        let (tx, rx) = channel();
        // The request can take seconds on a slow network, so it must not block the window.
        std::thread::spawn(move || {
            let _ = tx.send(feedback::send(&feedback, &context));
        });
        self.state = State::Sending(rx);
    }

    pub fn show(&mut self, ctx: &egui::Context, t: &Theme) {
        if let State::Sending(rx) = &self.state {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    self.state = State::Sent;
                    self.feedback.message.clear();
                    feedback::save_draft(&self.feedback);
                }
                Ok(Err(e)) => self.state = State::Failed(e),
                Err(TryRecvError::Disconnected) => {
                    self.state = State::Failed("It was not sent. Your text is kept here.".into())
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        if !self.open {
            return;
        }
        let texts = if self.feedback.kind == Kind::Bug { &BUG } else { &IDEA };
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
                        ui.label(RichText::new(texts.sent).font(font(W::SemiBold, 16.0)).color(t.text));
                        ui.label(RichText::new(texts.thanks).font(font(W::Regular, 13.0)).color(t.subtle));
                        ui.add_space(16.0);
                        if button(ui, t, "Close", true, true).clicked() {
                            close = true;
                        }
                    });
                    return;
                }
                let sending = matches!(self.state, State::Sending(_));
                let row = vec2(ui.available_width(), 30.0);
                ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
                    ui.label(RichText::new(texts.title).font(font(W::SemiBold, 16.0)).color(t.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if kind_switch(ui, t, &mut self.feedback.kind, !sending) {
                            self.focus = true;
                        }
                    });
                });
                // The title and the buttons stay in view when the window is too low for the whole dialog.
                let max_height = (ctx.content_rect().height() - 150.0).max(80.0);
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(max_height).min_scrolled_height(0.0).show(ui, |ui| {
                    caption(ui, t, texts.question);
                    let message = field(ui, t, "message", &mut self.feedback.message, texts.hint, 6, !sending);
                    if std::mem::take(&mut self.focus) {
                        message.request_focus();
                    }
                    ui.add_space(4.0);
                    caption(ui, t, "E-mail, if you want an answer");
                    field(ui, t, "email", &mut self.feedback.email, "you@example.com", 1, !sending);
                    if let Some(context) = &self.context {
                        ui.add_space(4.0);
                        caption(ui, t, "Goes with it");
                        facts(ui, t, context);
                    }
                });
                if let State::Failed(e) = &self.state {
                    ui.label(RichText::new(e).font(font(W::Medium, 12.0)).color(t.readable(t.love, t.surface)));
                }
                ui.add_space(10.0);
                let ready = !sending && !self.feedback.message.trim().is_empty();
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
            feedback::save_draft(&self.feedback);
        }
    }
}

fn caption(ui: &mut Ui, t: &Theme, text: &str) {
    ui.label(RichText::new(text).font(font(W::Medium, 12.0)).color(t.muted));
}

/// Everything that is sent besides the text and the e-mail.
fn facts(ui: &mut Ui, t: &Theme, context: &Context) {
    ui.spacing_mut().interact_size.y = 16.0;
    let mut fact = |label: &str, value: String| {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(72.0, 16.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(72.0);
                ui.label(RichText::new(label).font(font(W::Regular, 12.0)).color(t.subtle));
            });
            ui.label(RichText::new(value).font(font(W::Regular, 12.0)).color(t.text));
        });
    };
    fact("App", format!("{} {}", context.app, context.version));
    fact("System", format!("{}, {}", context.os, context.arch));
    if let Some(id) = &context.last_error {
        fact("Last error", format!("report {}", id.get(..8).unwrap_or(id)));
    }
}

/// Bug or Idea. Returns true when the person picks one.
fn kind_switch(ui: &mut Ui, t: &Theme, kind: &mut Kind, enabled: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(128.0, 30.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), t.base);
    let (left, right) = rect.shrink(3.0).split_left_right_at_fraction(0.5);
    let mut picked = false;
    for (value, label, rect) in [(Kind::Bug, "Bug", left), (Kind::Idea, "Idea", right)] {
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let resp = ui.interact(rect, Id::unique(("soroi-feedback-kind", label)), sense);
        let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
        let on = motion::toggle(ui.ctx(), resp.id.with("on"), *kind == value);
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), enabled && (resp.hovered() || resp.has_focus()));
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(on.max(0.4 * hover)));
        let color = if *kind == value { t.text } else { t.subtle };
        p.text(rect.center(), Align2::CENTER_CENTER, label, font(W::SemiBold, 13.0), color);
        if resp.clicked() {
            *kind = value;
            picked = true;
        }
    }
    picked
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

fn field(ui: &mut Ui, t: &Theme, name: &str, text: &mut String, hint: &str, rows: usize, enabled: bool) -> Response {
    let id = Id::unique(("soroi-report-field", name));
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
