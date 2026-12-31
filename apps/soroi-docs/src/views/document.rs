use std::sync::Arc;

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, CursorIcon, Layout, Popup, Rect, Response, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use crate::app::App;
use crate::doc::{Align as TextAlign, Kind, Style};
use crate::fonts::{CSS, FONTS, font_of};
use crate::layout::{FONT_SIZES, PageSize, block_font, color_of, points_of};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};
use crate::views::separator;

const TOOL_H: f32 = 48.0;
/// The height of one toolbar row when the toolbar wraps.
const ROW_H: f32 = 34.0;

/// The web app's text colours.
const TEXT_COLORS: [&str; 12] = ["#000000", "#434343", "#666666", "#999999", "#c00000", "#e36c09", "#b8860b", "#2e7d32", "#00838f", "#1f4e9c", "#5b2c9e", "#ad1457"];
/// The web app's highlight colours.
const HIGHLIGHTS: [&str; 12] = ["#fff59d", "#ffe0b2", "#ffcdd2", "#f8bbd0", "#e1bee7", "#c5cae9", "#bbdefb", "#b2ebf2", "#c8e6c9", "#e6ee9c", "#eeeeee", "#d7ccc8"];

const KINDS: [(&str, Kind); 7] = [
    ("Normal text", Kind::Paragraph),
    ("Heading 1", Kind::Heading(1)),
    ("Heading 2", Kind::Heading(2)),
    ("Heading 3", Kind::Heading(3)),
    ("Heading 4", Kind::Heading(4)),
    ("Quote", Kind::Quote),
    ("Code", Kind::Code { language: None }),
];

/// What the toolbar asked for. It runs after the toolbar is drawn.
enum Act {
    Undo(bool),
    Toggle(fn(&mut Style) -> &mut bool),
    Kind(Kind),
    Font(Option<Arc<str>>),
    Size(Option<Arc<str>>),
    Color(Option<Arc<str>>),
    Highlight(Option<Arc<str>>),
    Clear,
    Align(Option<TextAlign>),
    List(bool),
    PageBreak,
    PageSize(PageSize),
    Import,
    Export(bool),
    CopyFile(bool),
    ShowFile,
    Share(bool),
}

/// What the toolbar shows: the selection's common look.
struct Current {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    font: Option<usize>,
    size: Option<f32>,
    color: Option<Arc<str>>,
    highlight: Option<Arc<str>>,
    kind: Kind,
    align: Option<TextAlign>,
    can_undo: bool,
    can_redo: bool,
    page: PageSize,
    shared: bool,
}

fn current(app: &App) -> Option<Current> {
    let d = app.doc()?;
    let e = app.editor.as_ref()?;
    let styles = e.styles(d);
    let all = |f: fn(&Style) -> bool| !styles.is_empty() && styles.iter().all(f);
    let same = |f: fn(&Style) -> Option<Arc<str>>| {
        let first = styles.first().and_then(f);
        styles.iter().all(|s| f(s) == first).then_some(first).flatten()
    };
    let para = d.doc.para(e.cursor.block);
    let kind = para.map(|p| p.kind.clone()).unwrap_or(Kind::Paragraph);
    let fonts: Vec<usize> = styles.iter().map(|s| font_of(s.font.as_deref())).collect();
    let sizes: Vec<f32> = styles.iter().map(|s| points_of(s.size.as_deref()).unwrap_or(block_font(&kind).0)).collect();
    Some(Current {
        bold: all(|s| s.bold),
        italic: all(|s| s.italic),
        underline: all(|s| s.underline),
        strike: all(|s| s.strike),
        font: fonts.iter().all(|f| Some(f) == fonts.first()).then(|| fonts.first().copied()).flatten(),
        size: sizes.iter().all(|s| Some(s) == sizes.first()).then(|| sizes.first().copied()).flatten(),
        color: same(|s| s.color.clone()),
        highlight: same(|s| s.highlight.clone()),
        kind,
        align: para.and_then(|p| p.align),
        can_undo: e.can_undo(),
        can_redo: e.can_redo(),
        page: d.page_size,
        shared: d.share_id.is_some(),
    })
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let rows = match r.width() {
        w if w < 680.0 => 3,
        w if w < 1120.0 => 2,
        _ => 1,
    };
    let tool = Rect::from_min_size(r.min, vec2(r.width(), TOOL_H + (rows - 1) as f32 * ROW_H));
    let body = Rect::from_min_max(pos2(r.min.x, tool.max.y), r.max);
    let p = ui.painter().clone();
    p.rect_filled(tool, 0.0, t.base);
    p.line_segment([tool.left_bottom(), tool.right_bottom()], Stroke::new(1.0, t.hl_low));
    let Some(cur) = current(app) else { return };
    let mut act = None;
    ui.scope_builder(UiBuilder::new().max_rect(tool.shrink2(vec2(14.0, 8.0))), |ui| act = toolbar(ui, t, &cur, app, rows));
    let ctx = ui.ctx().clone();
    if let Some(a) = act {
        run(&ctx, app, a);
    }
    let Some(i) = app.doc_index() else { return };
    let App { editor, docs, images, .. } = app;
    let Some(ed) = editor.as_mut() else { return };
    let d = &mut docs[i];
    let out = ui.scope_builder(UiBuilder::new().max_rect(body), |ui| crate::editor::view::show(ui, t, ed, d, images, false)).inner;
    if out.changed {
        let id = d.id.clone();
        app.changed(&id);
    }
    if let Some(url) = out.open_url {
        crate::signin::open_url(&url);
    }
}

fn run(ctx: &egui::Context, app: &mut App, a: Act) {
    match a {
        Act::Import => return app.pick_file(ctx),
        Act::Export(pdf) => return app.export(ctx, pdf),
        Act::CopyFile(pdf) => return app.copy_file(ctx, pdf),
        Act::ShowFile => return app.show_file(ctx),
        Act::Share(on) => return app.share(ctx, on),
        Act::PageSize(s) => return app.set_page_size(s),
        _ => {}
    }
    let Some(i) = app.doc_index() else { return };
    let rev = app.docs[i].rev;
    let App { editor, docs, .. } = app;
    let Some(ed) = editor.as_mut() else { return };
    let d = &mut docs[i];
    match a {
        Act::Undo(redo) => {
            ed.undo(d, redo);
        }
        Act::Toggle(flag) => ed.toggle(d, flag),
        Act::Kind(k) => ed.set_kind(d, k),
        Act::Font(f) => ed.restyle(d, move |s| s.font = f.clone()),
        Act::Size(v) => ed.restyle(d, move |s| s.size = v.clone()),
        Act::Color(c) => ed.restyle(d, move |s| s.color = c.clone()),
        Act::Highlight(h) => ed.restyle(d, move |s| s.highlight = h.clone()),
        Act::Clear => ed.clear_format(d),
        Act::Align(al) => ed.set_align(d, al),
        Act::List(ordered) => ed.toggle_list(d, ordered),
        Act::PageBreak => ed.page_break(d),
        _ => {}
    }
    ed.want_focus = true;
    if d.rev != rev {
        let id = d.id.clone();
        app.changed(&id);
    }
}

fn tool(ui: &mut Ui, t: &Theme, ic: Icon, on: bool, enabled: bool, tip: &str) -> bool {
    let resp = ui.add_enabled_ui(enabled, |ui| parts::icon_button(ui, t, ic, on)).inner;
    resp.on_hover_text(tip).clicked()
}

/// One row of a toolbar menu, with a check mark on the chosen one.
fn menu_row(ui: &mut Ui, t: &Theme, label: &str, on: bool, text_font: Option<egui::FontId>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(200.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_low);
    }
    if on {
        parts::icon(p, pos2(rect.min.x + 14.0, rect.center().y), Icon::Check, 13.0, t.iris);
    }
    let at = pos2(rect.min.x + 30.0, rect.center().y);
    match text_font {
        Some(f) => {
            p.text(at, Align2::LEFT_CENTER, label, f, t.text);
        }
        None => {
            parts::text(p, at, Align2::LEFT_CENTER, label, W::Medium, 12.5, t.text);
        }
    }
    resp
}

/// A toolbar button with a painted chevron, since the UI font has no arrow glyphs.
fn drop_button(ui: &mut Ui, t: &Theme, label: &str, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 29.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let hover = resp.hovered() || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
    if hover {
        p.rect_filled(rect, CornerRadius::same(8), t.hl_low);
    }
    let c = if hover { t.text } else { t.subtle };
    let shown = parts::fit(p, label, W::SemiBold, 12.0, width - 30.0);
    parts::text(p, pos2(rect.min.x + 10.0, rect.center().y), Align2::LEFT_CENTER, &shown, W::SemiBold, 12.0, c);
    let x = rect.max.x - 12.0;
    let y = rect.center().y;
    p.line(vec![pos2(x - 3.5, y - 1.5), pos2(x, y + 2.0), pos2(x + 3.5, y - 1.5)], Stroke::new(1.5, c));
    resp
}

fn menu<R>(resp: &Response, t: &Theme, add: impl FnOnce(&mut Ui) -> Option<R>) -> Option<R> {
    let mut out = None;
    Popup::menu(resp).frame(parts::float_frame(t).inner_margin(6)).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        out = add(ui);
        if out.is_some() {
            ui.close();
        }
    });
    out
}

/// A grid of colour swatches with a "none" row. `Some(None)` is the none row.
fn swatches(ui: &mut Ui, t: &Theme, colors: &[&str], current: Option<&str>, none: &str) -> Option<Option<Arc<str>>> {
    let mut picked = None;
    for row in colors.chunks(6) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for &c in row {
                let (rect, r) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                let r = r.on_hover_cursor(CursorIcon::PointingHand);
                let color = color_of(c).unwrap_or(Color32::GRAY);
                ui.painter().rect_filled(rect.shrink(if r.hovered() { 0.0 } else { 1.5 }), CornerRadius::same(6), color);
                if current.is_some_and(|x| x.eq_ignore_ascii_case(c)) {
                    let mark = if crate::theme::contrast(color, Color32::WHITE) > 3.0 { Color32::WHITE } else { Color32::BLACK };
                    parts::icon(ui.painter(), rect.center(), Icon::Check, 13.0, mark);
                }
                if r.clicked() {
                    picked = Some(Some(Arc::from(c)));
                }
            }
        });
        ui.add_space(6.0);
    }
    if menu_row(ui, t, none, current.is_none(), None).clicked() {
        picked = Some(None);
    }
    picked
}

fn toolbar(ui: &mut Ui, t: &Theme, c: &Current, app: &App, rows: usize) -> Option<Act> {
    type Tools = fn(&mut Ui, &Theme, &Current) -> Option<Act>;
    let lines: &[&[Tools]] = match rows {
        1 => &[&[block_tools, text_tools, list_tools]],
        2 => &[&[block_tools], &[text_tools, list_tools]],
        _ => &[&[block_tools], &[text_tools], &[list_tools]],
    };
    let files = if rows == 3 { 2 } else { 0 };
    let r = ui.max_rect();
    let mut act = None;
    for (i, groups) in lines.iter().enumerate() {
        let top = r.max.y - (rows - i) as f32 * ROW_H;
        let line = if rows == 1 { r } else { Rect::from_min_size(pos2(r.min.x, top), vec2(r.width(), ROW_H)) };
        ui.scope_builder(UiBuilder::new().max_rect(line), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (j, tools) in groups.iter().enumerate() {
                    if j > 0 {
                        separator(ui, t);
                    }
                    act = tools(ui, t, c).or(act.take());
                }
                if i == files {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| act = file_tools(ui, t, c, app).or(act.take()));
                }
            });
        });
    }
    act
}

fn block_tools(ui: &mut Ui, t: &Theme, c: &Current) -> Option<Act> {
    let k = parts::key_hint;
    let mut act = None;
    let mut set = |a: Act| act = Some(a);
    if tool(ui, t, Icon::Undo, false, c.can_undo, &format!("Undo ({})", k("Ctrl+Z"))) {
        set(Act::Undo(false));
    }
    if tool(ui, t, Icon::Redo, false, c.can_redo, &format!("Redo ({})", k("Ctrl+Y"))) {
        set(Act::Undo(true));
    }
    separator(ui, t);
    let kind_label = KINDS.iter().find(|(_, kd)| std::mem::discriminant(kd) == std::mem::discriminant(&c.kind) && (!matches!(kd, Kind::Heading(_)) || *kd == c.kind)).map_or("List", |(l, _)| *l);
    let resp = drop_button(ui, t, kind_label, 118.0).on_hover_text("Text style");
    if let Some(kd) = menu(&resp, t, |ui| {
        let mut out = None;
        for (label, kd) in KINDS.iter() {
            let (pt, _) = block_font(kd);
            let f = crate::fonts::font_id(if matches!(kd, Kind::Code { .. }) { crate::fonts::MONO } else { 0 }, matches!(kd, Kind::Heading(3 | 4)), false, (pt * 1.05).clamp(12.0, 21.0));
            if menu_row(ui, t, label, *kd == c.kind, Some(f)).clicked() {
                out = Some(kd.clone());
            }
        }
        out
    }) {
        set(Act::Kind(kd));
    }
    let font_label = c.font.map_or("Mixed", |f| FONTS[f].0);
    let resp = drop_button(ui, t, font_label, 128.0).on_hover_text("Font");
    if let Some(f) = menu(&resp, t, |ui| {
        let mut out = None;
        for (i, (name, _)) in FONTS.iter().enumerate() {
            let found = crate::fonts::faces().found[i];
            let resp = menu_row(ui, t, name, c.font == Some(i), Some(crate::fonts::font_id(i, false, false, 14.0)));
            let resp = if found { resp } else { resp.on_hover_text("Not on this computer. Docs shows a look-alike, the web and Word use the real font.") };
            if resp.clicked() {
                out = Some(i);
            }
        }
        out
    }) {
        set(Act::Font((f != crate::fonts::DEFAULT_FONT).then(|| Arc::from(CSS[f]))));
    }
    let size_label = c.size.map_or("–".to_string(), |s| format!("{s}"));
    let resp = drop_button(ui, t, &size_label, 52.0).on_hover_text("Size");
    if let Some(s) = menu(&resp, t, |ui| {
        let mut out = None;
        for s in FONT_SIZES {
            if menu_row(ui, t, &format!("{s}"), c.size == Some(s), None).clicked() {
                out = Some(s);
            }
        }
        out
    }) {
        let default = block_font(&c.kind).0;
        set(Act::Size((s != default).then(|| Arc::from(format!("{s}pt")))));
    }
    act
}

fn text_tools(ui: &mut Ui, t: &Theme, c: &Current) -> Option<Act> {
    let k = parts::key_hint;
    let mut act = None;
    let mut set = |a: Act| act = Some(a);
    if tool(ui, t, Icon::Bold, c.bold, true, &format!("Bold ({})", k("Ctrl+B"))) {
        set(Act::Toggle(|s| &mut s.bold));
    }
    if tool(ui, t, Icon::Italic, c.italic, true, &format!("Italic ({})", k("Ctrl+I"))) {
        set(Act::Toggle(|s| &mut s.italic));
    }
    if tool(ui, t, Icon::Underline, c.underline, true, &format!("Underline ({})", k("Ctrl+U"))) {
        set(Act::Toggle(|s| &mut s.underline));
    }
    if tool(ui, t, Icon::Strike, c.strike, true, &format!("Strikethrough ({})", k("Ctrl+Shift+S"))) {
        set(Act::Toggle(|s| &mut s.strike));
    }
    let resp = ui.add(|ui: &mut Ui| {
        let r = parts::icon_button(ui, t, Icon::TextColor, false);
        let bar = Rect::from_center_size(r.rect.center() + vec2(0.0, 7.5), vec2(12.0, 2.5));
        ui.painter().rect_filled(bar, 1.0, c.color.as_deref().and_then(color_of).unwrap_or(t.text));
        r
    });
    if let Some(col) = menu(&resp.on_hover_text("Text colour"), t, |ui| swatches(ui, t, &TEXT_COLORS, c.color.as_deref(), "Default")) {
        set(Act::Color(col));
    }
    let resp = ui.add(|ui: &mut Ui| parts::icon_button(ui, t, Icon::Fill, c.highlight.is_some()));
    if let Some(h) = menu(&resp.on_hover_text("Highlight"), t, |ui| swatches(ui, t, &HIGHLIGHTS, c.highlight.as_deref(), "No highlight")) {
        set(Act::Highlight(h));
    }
    if tool(ui, t, Icon::ClearFormat, false, true, &format!("Clear formatting ({})", k("Ctrl+\\"))) {
        set(Act::Clear);
    }
    separator(ui, t);
    for (al, ic, tip) in [
        (None, Icon::AlignLeft, "Align left"),
        (Some(TextAlign::Center), Icon::AlignCenter, "Center"),
        (Some(TextAlign::Right), Icon::AlignRight, "Align right"),
        (Some(TextAlign::Justify), Icon::AlignJustify, "Justify"),
    ] {
        let on = c.align.filter(|a| *a != TextAlign::Left) == al;
        if tool(ui, t, ic, on, true, tip) {
            set(Act::Align(al));
        }
    }
    act
}

fn list_tools(ui: &mut Ui, t: &Theme, c: &Current) -> Option<Act> {
    let k = parts::key_hint;
    let mut act = None;
    let mut set = |a: Act| act = Some(a);
    let list = |o: bool| matches!(c.kind, Kind::Item { ordered, .. } if ordered == o);
    if tool(ui, t, Icon::Bullets, list(false), true, &format!("Bulleted list ({})", k("Ctrl+Shift+8"))) {
        set(Act::List(false));
    }
    if tool(ui, t, Icon::Numbers, list(true), true, &format!("Numbered list ({})", k("Ctrl+Shift+7"))) {
        set(Act::List(true));
    }
    if tool(ui, t, Icon::PageBreak, false, true, &format!("Page break ({})", k("Ctrl+Enter"))) {
        set(Act::PageBreak);
    }
    act
}

fn file_tools(ui: &mut Ui, t: &Theme, c: &Current, app: &App) -> Option<Act> {
    let k = parts::key_hint;
    let mut act = None;
    let mut set = |a: Act| act = Some(a);
    if let Some(on) = share_menu(ui, t, app, c.shared) {
        set(Act::Share(on));
    }
    let resp = ui.add(|ui: &mut Ui| parts::icon_button(ui, t, Icon::Export, false)).on_hover_text("Save, copy or show the file");
    let files = if cfg!(target_os = "macos") { "Save and show in Finder" } else { "Save and show in Files" };
    if let Some(a) = menu(&resp, t, |ui| {
        let mut out = None;
        for (label, a) in [
            ("Save as Word (.docx)", Act::Export(false)),
            (&format!("Save as PDF ({})", k("Ctrl+P")), Act::Export(true)),
            ("Copy as Word file", Act::CopyFile(false)),
            ("Copy as PDF file", Act::CopyFile(true)),
            (files, Act::ShowFile),
        ] {
            if menu_row(ui, t, label, false, None).clicked() {
                out = Some(a);
            }
        }
        out
    }) {
        set(a);
    }
    if tool(ui, t, Icon::Import, false, true, &format!("Open a Word or Markdown file as a new document ({})", k("Ctrl+O"))) {
        set(Act::Import);
    }
    let resp = drop_button(ui, t, c.page.label(), 70.0).on_hover_text("Paper size");
    if let Some(s) = menu(&resp, t, |ui| {
        let mut out = None;
        for s in [PageSize::A4, PageSize::Letter] {
            if menu_row(ui, t, s.label(), c.page == s, None).clicked() {
                out = Some(s);
            }
        }
        out
    }) {
        set(Act::PageSize(s));
    }
    act
}

fn share_menu(ui: &mut Ui, t: &Theme, app: &App, shared: bool) -> Option<bool> {
    let resp = ui
        .add_enabled_ui(!app.sharing, |ui| parts::button(ui, t, if shared { "Shared" } else { "Share" }, Btn::Ghost, Some(Icon::Share), None))
        .inner;
    let mut act = None;
    Popup::menu(&resp).frame(parts::float_frame(t).inner_margin(10)).show(|ui| {
        ui.set_max_width(260.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(
            egui::RichText::new("Anyone with the link can read the document, but not change it. Turning it off kills the link for good.")
                .font(font(W::Regular, 12.0))
                .color(t.subtle),
        );
        if parts::button(ui, t, "Copy public link", Btn::Primary, None, None).clicked() {
            act = Some(true);
        }
        if shared && parts::button(ui, t, "Turn the link off", Btn::Secondary, None, None).clicked() {
            act = Some(false);
        }
        if act.is_some() {
            ui.close();
        }
    });
    act
}
