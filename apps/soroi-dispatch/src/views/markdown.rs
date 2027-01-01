//! Claude's Markdown, drawn like Claude Code draws it in a terminal: one monospace font, bold,
//! inline code, links you can click, lists, quotes, code blocks and tables.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::text_selection::LabelSelectionState;
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontData, FontFamily, FontId, FontInsert, FontPriority, InsertFontFamily,
    Label, Margin, Rect, Sense, Stroke, Ui, pos2, vec2,
};

use crate::theme::{Theme, W, font};

const BOLD: &str = "dispatch-mono-bold";

/// Adds Geist Mono SemiBold for bold text. The theme has only the regular and medium weights.
pub fn install_font(ctx: &egui::Context) {
    ctx.add_font(FontInsert {
        name: BOLD.into(),
        data: FontData::from_static(include_bytes!("../../assets/fonts/GeistMono-SemiBold.ttf")),
        families: vec![InsertFontFamily { family: FontFamily::Name(BOLD.into()), priority: FontPriority::Highest }],
    });
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Draws `text` as Markdown at `size`, in the color `color`.
pub fn show(ui: &mut Ui, t: &Theme, text: &str, size: f32, color: Color32) {
    ui.spacing_mut().item_spacing.y = size * 0.5;
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    let mut para: Vec<&str> = Vec::new();
    let flush = |ui: &mut Ui, para: &mut Vec<&str>| {
        if !para.is_empty() {
            let joined = para.join("\n");
            rich(ui, t, &joined, size, color);
            para.clear();
        }
    };
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            flush(ui, &mut para);
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            code_block(ui, t, &code.join("\n"), size);
        } else if trimmed.is_empty() {
            flush(ui, &mut para);
        } else if trimmed.starts_with('|') {
            flush(ui, &mut para);
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                rows.push(lines[i].trim());
                i += 1;
            }
            table(ui, t, &rows, size, color);
            continue;
        } else if let Some(h) = heading(trimmed) {
            flush(ui, &mut para);
            let mut job = LayoutJob::default();
            let mut links = Vec::new();
            inline(&mut job, &mut links, h, size, t.text, t, true);
            paint(ui, job, &links, t.text, true);
        } else if is_rule(trimmed) {
            flush(ui, &mut para);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), size * 0.6), Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, t.hl_med));
        } else if let Some((marker, rest)) = list_item(trimmed) {
            flush(ui, &mut para);
            let indent = (line.len() - trimmed.len()) as f32 / 2.0;
            item(ui, t, indent, &marker, rest, size, color);
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            flush(ui, &mut para);
            quote(ui, t, rest.trim_start(), size);
        } else {
            para.push(line);
        }
        i += 1;
    }
    flush(ui, &mut para);
}

fn heading(s: &str) -> Option<&str> {
    let n = s.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&n).then(|| s[n..].strip_prefix(' ')).flatten()
}

fn is_rule(s: &str) -> bool {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    s.len() >= 3 && (s.chars().all(|c| c == '-') || s.chars().all(|c| c == '*') || s.chars().all(|c| c == '_'))
}

/// `- x`, `* x`, `+ x` give a bullet; `1. x` and `1) x` keep their number.
fn list_item(s: &str) -> Option<(String, &str)> {
    for b in ["- ", "* ", "+ "] {
        if let Some(rest) = s.strip_prefix(b) {
            return Some(("\u{2022}".into(), rest));
        }
    }
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        let rest = &s[digits..];
        for sep in [". ", ") "] {
            if let Some(r) = rest.strip_prefix(sep) {
                return Some((format!("{}.", &s[..digits]), r));
            }
        }
    }
    None
}

fn item(ui: &mut Ui, t: &Theme, indent: f32, marker: &str, rest: &str, size: f32, color: Color32) {
    let char_w = size * 0.6;
    let lead = indent * char_w * 2.0 + char_w * (marker.chars().count() as f32 + 1.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(indent * char_w * 2.0);
        let (r, _) = ui.allocate_exact_size(vec2(lead - indent * char_w * 2.0, size * 1.3), Sense::hover());
        let c = if marker == "\u{2022}" { t.muted } else { t.subtle };
        ui.painter().text(r.left_top(), egui::Align2::LEFT_TOP, marker, font(W::MonoMedium, size), c);
        ui.vertical(|ui| rich(ui, t, rest, size, color));
    });
}

fn quote(ui: &mut Ui, t: &Theme, rest: &str, size: f32) {
    egui::Frame::NONE.fill(t.surface).corner_radius(6).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        rich(ui, t, rest, size, t.subtle);
    });
}

/// A code block with a Copy button in its top right corner. The text keeps clear of the button.
fn code_block(ui: &mut Ui, t: &Theme, code: &str, size: f32) {
    let margin = Margin { left: 12, right: 72, top: 9, bottom: 9 };
    let frame = egui::Frame::NONE.fill(t.surface).corner_radius(8).inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let job = LayoutJob::simple(code.to_string(), font(W::Mono, size - 1.0), t.text, ui.available_width());
        paint(ui, job, &[], t.text, true);
    });
    let r = frame.response.rect;
    let button = Rect::from_min_size(pos2(r.max.x - 66.0, r.min.y + 6.0), vec2(60.0, 24.0));
    let id = frame.response.id.with("copy code");
    let resp = ui.interact(button, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let now = ui.input(|i| i.time);
    if resp.clicked() {
        ui.ctx().copy_text(code.to_string());
        ui.ctx().data_mut(|d| d.insert_temp(id, now));
    }
    let copied = ui.ctx().data(|d| d.get_temp::<f64>(id)).is_some_and(|at| now - at < 1.5);
    if copied {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(button, CornerRadius::same(6), t.overlay);
    }
    let (label, c) = if copied {
        ("Copied", t.readable(t.foam, t.surface))
    } else {
        ("Copy", if resp.hovered() { t.text } else { t.muted })
    };
    p.text(button.center(), egui::Align2::CENTER_CENTER, label, font(W::Medium, 12.0), c);
}

/// Tables line up because the font is monospace: each column is as wide as its widest cell.
/// A table that fits the width, like Claude Code in a terminal: columns keep their natural width
/// while they fit, the widest ones shrink when they do not, and long cells wrap. Nothing scrolls
/// sideways.
fn table(ui: &mut Ui, t: &Theme, rows: &[&str], size: f32, color: Color32) {
    let cells = |r: &str| -> Vec<String> {
        let r = r.trim().trim_start_matches('|').trim_end_matches('|');
        r.split('|').map(|c| c.trim().to_string()).collect()
    };
    let is_sep = |r: &str| r.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '));
    let body: Vec<Vec<String>> = rows.iter().filter(|r| !is_sep(r)).map(|r| cells(r)).collect();
    let n = body.iter().map(Vec::len).max().unwrap_or(0);
    if n == 0 {
        return;
    }
    let job_of = |text: &str, head: bool| {
        let (mut job, mut links) = (LayoutJob::default(), Vec::new());
        inline(&mut job, &mut links, text, size, if head { t.text } else { color }, t, head);
        (job, links)
    };
    const GAP: f32 = 24.0;
    let natural: Vec<f32> = (0..n)
        .map(|i| {
            let w = |r: &Vec<String>, ri: usize| {
                let (job, _) = job_of(r.get(i).map_or("", String::as_str), ri == 0);
                ui.painter().layout_job(job).size().x
            };
            body.iter().enumerate().map(|(ri, r)| w(r, ri)).fold(0.0, f32::max).ceil()
        })
        .collect();
    let widths = fit(&natural, ui.available_width() - GAP * (n - 1) as f32);
    let p = ui.painter().clone();
    for (ri, r) in body.iter().enumerate() {
        let top = ui.cursor().min.y;
        let row = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (ci, w) in widths.iter().enumerate() {
                let (job, links) = job_of(r.get(ci).map_or("", String::as_str), ri == 0);
                ui.allocate_ui_with_layout(vec2(*w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(*w);
                    paint(ui, job, &links, color, true);
                });
            }
        });
        let rr = row.response.rect;
        let mut x = rr.min.x;
        for w in &widths[..n - 1] {
            x += w + GAP / 2.0;
            p.vline(x, top..=rr.max.y + 3.0, Stroke::new(1.0, t.hl_med));
            x += GAP / 2.0;
        }
        if ri == 0 {
            p.hline(rr.min.x..=rr.max.x, rr.max.y + 3.0, Stroke::new(1.0, t.hl_high));
        }
        ui.add_space(6.0);
    }
}

/// Column widths for `avail`: every column gets its natural width when all fit. Else the narrow
/// ones keep theirs and the rest share what is left equally.
fn fit(natural: &[f32], avail: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= avail {
        return natural.to_vec();
    }
    let mut out = vec![0.0; natural.len()];
    let mut open: Vec<usize> = (0..natural.len()).collect();
    let mut left = avail.max(0.0);
    loop {
        let share = left / open.len().max(1) as f32;
        let (small, big): (Vec<usize>, Vec<usize>) = open.iter().partition(|i| natural[**i] <= share);
        if small.is_empty() {
            for i in &big {
                out[*i] = share.max(40.0);
            }
            return out;
        }
        for i in small {
            out[i] = natural[i];
            left -= natural[i];
        }
        open = big;
        if open.is_empty() {
            return out;
        }
    }
}

/// Plain text whose links open on a click, like your messages and the outcome lines.
/// `sans`: the UI font instead of the transcript's mono font; code stays mono.
pub fn linked(ui: &mut Ui, t: &Theme, text: &str, size: f32, color: Color32, sans: bool) {
    let mut job = LayoutJob::default();
    let mut links = Vec::new();
    for (style, s, url) in spans(text) {
        let mono = style == Style::Code || !sans;
        let mut f = TextFormat::simple(font(if mono { W::MonoMedium } else { W::Medium }, size), color);
        if url.is_some() {
            f.color = t.readable(t.iris, t.base);
            f.underline = Stroke::new(1.0, f.color.gamma_multiply(0.6));
        }
        // Your own text shows as you wrote it, so ** and ` stay.
        let shown = match style {
            Style::Code => format!("`{s}`"),
            Style::Bold => format!("**{s}**"),
            Style::Italic => format!("*{s}*"),
            Style::Link if url.as_deref() != Some(s.as_str()) => format!("[{s}]({})", url.clone().unwrap_or_default()),
            _ => s,
        };
        let start = job.text.chars().count();
        job.append(&shown, 0.0, f);
        if let Some(u) = url {
            links.push((start..job.text.chars().count(), u));
        }
    }
    paint(ui, job, &links, color, true);
}

/// One paragraph of inline Markdown.
fn rich(ui: &mut Ui, t: &Theme, text: &str, size: f32, color: Color32) {
    let mut job = LayoutJob::default();
    let mut links = Vec::new();
    inline(&mut job, &mut links, text, size, color, t, false);
    paint(ui, job, &links, color, true);
}

/// Lays the job out as a selectable label. A click on a link opens it.
/// `wrap`: break lines at the available width.
pub fn paint(ui: &mut Ui, job: LayoutJob, links: &[(Range<usize>, String)], color: Color32, wrap: bool) {
    let label = Label::new(job).sense(Sense::click());
    let label = if wrap { label.wrap() } else { label.extend() };
    let (pos, galley, resp) = label.layout_in_ui(ui);
    let hit = resp.hover_pos().and_then(|p| link_at(&galley, p - pos, links));
    super::find::mark(ui, pos, &galley);
    LabelSelectionState::label_text_selection(ui, &resp, pos, galley, color, Stroke::NONE);
    if let Some(url) = hit {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if resp.clicked() {
            open(&url);
        }
    }
}

fn link_at(galley: &Arc<egui::Galley>, at: egui::Vec2, links: &[(Range<usize>, String)]) -> Option<String> {
    if !galley.rect.expand(2.0).contains(at.to_pos2()) {
        return None;
    }
    let i = galley.cursor_from_pos(at).index.0;
    links.iter().find(|(r, _)| r.contains(&i)).map(|(_, u)| u.clone())
}

/// Opens a link in the default browser, or a file in its default app.
pub fn open(url: &str) {
    // xdg-open reads the type from the content, so a CSV file reads as text/plain and opens in a
    // text editor. Spreadsheets go to Sheets when it is installed.
    if is_sheet(url) && spawn("soroi-sheets", url) {
        return;
    }
    spawn(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }, url);
}

fn spawn(program: &str, arg: &str) -> bool {
    std::process::Command::new(program)
        .arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

/// A local spreadsheet file that Sheets can open.
fn is_sheet(path: &str) -> bool {
    let p = std::path::Path::new(path);
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase());
    p.is_absolute() && matches!(ext.as_deref(), Some("csv" | "tsv" | "tab" | "xlsx" | "xlsm" | "ods"))
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Plain,
    Bold,
    Italic,
    Code,
    Link,
}

/// Splits inline Markdown into styled runs: `code`, **bold**, *italic*, [text](url) and bare URLs.
fn spans(s: &str) -> Vec<(Style, String, Option<String>)> {
    let mut out: Vec<(Style, String, Option<String>)> = Vec::new();
    let mut plain = String::new();
    let b = s.as_bytes();
    let mut i = 0;
    let push_plain = |plain: &mut String, out: &mut Vec<(Style, String, Option<String>)>| {
        if !plain.is_empty() {
            out.push((Style::Plain, std::mem::take(plain), None));
        }
    };
    while i < s.len() {
        let rest = &s[i..];
        let prev = s[..i].chars().next_back();
        let word_start = prev.is_none_or(|c| !c.is_alphanumeric());
        if rest.starts_with('\\') && rest.len() > 1 {
            let c = rest[1..].chars().next().unwrap_or('\\');
            if c.is_ascii_punctuation() {
                plain.push(c);
                i += 1 + c.len_utf8();
                continue;
            }
        }
        if rest.starts_with('`')
            && let Some(end) = rest[1..].find('`')
        {
            push_plain(&mut plain, &mut out);
            let code = &rest[1..1 + end];
            // Claude often puts a dev server address in backticks. It still opens on a click.
            let url =
                (code.starts_with("https://") || code.starts_with("http://")) && !code.contains(char::is_whitespace);
            out.push((Style::Code, code.to_string(), url.then(|| code.to_string())));
            i += end + 2;
            continue;
        }
        if (rest.starts_with("**") || rest.starts_with("__"))
            && let Some(end) = rest[2..].find(&rest[..2])
            && end > 0
        {
            push_plain(&mut plain, &mut out);
            out.push((Style::Bold, rest[2..2 + end].to_string(), None));
            i += end + 4;
            continue;
        }
        if (b[i] == b'*' || (b[i] == b'_' && word_start))
            && rest.len() > 2
            && !rest[1..].starts_with(char::is_whitespace)
            && let Some(end) = rest[1..].find(b[i] as char)
            && end > 0
            && !rest[1..1 + end].ends_with(char::is_whitespace)
            && (b[i] == b'*' || rest[2 + end..].chars().next().is_none_or(|c| !c.is_alphanumeric()))
        {
            push_plain(&mut plain, &mut out);
            out.push((Style::Italic, rest[1..1 + end].to_string(), None));
            i += end + 2;
            continue;
        }
        if rest.starts_with('[')
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close + 2..].find(')')
        {
            let label = &rest[1..close];
            let url = &rest[close + 2..close + 2 + end];
            if !label.contains(']') && !url.contains(char::is_whitespace) {
                push_plain(&mut plain, &mut out);
                out.push((Style::Link, label.to_string(), Some(url.to_string())));
                i += close + 3 + end;
                continue;
            }
        }
        if word_start && (rest.starts_with("https://") || rest.starts_with("http://")) {
            let mut end = rest.find(|c: char| c.is_whitespace() || c == '<' || c == '>').unwrap_or(rest.len());
            while end > 0 && rest[..end].ends_with(['.', ',', ';', ':', ')', '!', '?', '\'', '"']) {
                if rest[..end].ends_with(')') && rest[..end].matches('(').count() >= rest[..end].matches(')').count() {
                    break;
                }
                end -= 1;
            }
            push_plain(&mut plain, &mut out);
            out.push((Style::Link, rest[..end].to_string(), Some(rest[..end].to_string())));
            i += end;
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        plain.push(c);
        i += c.len_utf8();
    }
    push_plain(&mut plain, &mut out);
    out
}

fn inline(
    job: &mut LayoutJob,
    links: &mut Vec<(Range<usize>, String)>,
    s: &str,
    size: f32,
    color: Color32,
    t: &Theme,
    strong: bool,
) {
    for (style, text, url) in spans(s) {
        let base = if strong { bold(size) } else { font(W::MonoMedium, size) };
        let mut f = TextFormat::simple(base, color);
        match style {
            Style::Plain => {}
            Style::Bold => {
                f.font_id = bold(size);
                f.color = t.text;
            }
            Style::Italic => f.italics = true,
            Style::Code => {
                f.color = t.readable(t.foam, t.base);
                if url.is_some() {
                    f.underline = Stroke::new(1.0, f.color.gamma_multiply(0.6));
                }
            }
            Style::Link => {
                f.color = t.readable(t.iris, t.base);
                f.underline = Stroke::new(1.0, f.color.gamma_multiply(0.6));
            }
        }
        let start = job.text.chars().count();
        job.append(&text, 0.0, f);
        if let Some(u) = url {
            links.push((start..job.text.chars().count(), u));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreadsheets_open_in_sheets() {
        assert!(is_sheet("/tmp/orders.csv"));
        assert!(is_sheet("/tmp/Report.XLSX"));
        assert!(!is_sheet("/tmp/shot.png"));
        assert!(!is_sheet("http://localhost:5173/x.csv"));
    }

    fn kinds(s: &str) -> Vec<(u8, String)> {
        spans(s)
            .into_iter()
            .map(|(k, t, _)| {
                let n = match k {
                    Style::Plain => 0,
                    Style::Bold => 1,
                    Style::Italic => 2,
                    Style::Code => 3,
                    Style::Link => 4,
                };
                (n, t)
            })
            .collect()
    }

    #[test]
    fn splits_inline_markdown() {
        assert_eq!(
            kinds("Run `cargo test` in **apps/x**, see [docs](https://a.b/c)."),
            vec![
                (0, "Run ".into()),
                (3, "cargo test".into()),
                (0, " in ".into()),
                (1, "apps/x".into()),
                (0, ", see ".into()),
                (4, "docs".into()),
                (0, ".".into()),
            ]
        );
        assert_eq!(
            kinds("Open https://x.dev/a_b. snake_case_name stays"),
            vec![(0, "Open ".into()), (4, "https://x.dev/a_b".into()), (0, ". snake_case_name stays".into())]
        );
        assert_eq!(kinds("2 * 3 * 4 and *this*"), vec![(0, "2 * 3 * 4 and ".into()), (2, "this".into())]);
        assert_eq!(spans("[a](https://u)")[0].2.as_deref(), Some("https://u"));
        assert_eq!(spans("dev at `http://x.localhost:3160`")[1].2.as_deref(), Some("http://x.localhost:3160"));
        assert_eq!(spans("`cargo test`")[0].2, None);
    }

    /// Runs one frame of a code block and returns what it copied.
    fn frame(ctx: &egui::Context, text: &str, events: Vec<egui::Event>) -> Option<String> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(700.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| show(ui, &Theme::MAIN, text, 16.0, Color32::WHITE));
        out.textures_delta.clear();
        out.platform_output.commands.into_iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(s) => Some(s),
            _ => None,
        })
    }

    #[test]
    fn copies_keep_every_tab() {
        let rows = "a.one\t%1 tulemust\t%1 results\tРезультатов: %1\tRezultāti: %1\t\t\n\
                    a.two\t1 tulemus\t1 result\t1 результат\t1 rezultāts\t\t\n\
                    a.three\tEi leitud ühtegi tellimust.\tNo orders match your search.\tНе найдено.\tNeatbilst.\t\t";
        let text = format!("```\n{rows}\n```");
        let press = |p, pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        install_font(&ctx);
        frame(&ctx, &text, vec![]);

        let button = pos2(664.0, 18.0);
        frame(&ctx, &text, vec![egui::Event::PointerMoved(button)]);
        frame(&ctx, &text, vec![press(button, true)]);
        assert_eq!(frame(&ctx, &text, vec![press(button, false)]).as_deref(), Some(rows));

        let (from, to) = (pos2(13.0, 12.0), pos2(620.0, 300.0));
        frame(&ctx, &text, vec![egui::Event::PointerMoved(from)]);
        frame(&ctx, &text, vec![press(from, true)]);
        frame(&ctx, &text, vec![egui::Event::PointerMoved(to)]);
        frame(&ctx, &text, vec![press(to, false)]);
        assert_eq!(frame(&ctx, &text, vec![egui::Event::Copy]).as_deref(), Some(rows));
    }

    #[test]
    fn fits_table_columns() {
        assert_eq!(fit(&[50.0, 80.0], 300.0), vec![50.0, 80.0]);
        assert_eq!(fit(&[50.0, 400.0, 300.0], 450.0), vec![50.0, 200.0, 200.0]);
    }

    #[test]
    fn finds_blocks() {
        assert_eq!(heading("## Plan"), Some("Plan"));
        assert_eq!(heading("#hashtag"), None);
        assert_eq!(list_item("- x").map(|(m, r)| (m, r.to_string())), Some(("\u{2022}".into(), "x".into())));
        assert_eq!(list_item("12. y").map(|(m, _)| m), Some("12.".into()));
        assert!(list_item("2024 was").is_none());
        assert!(is_rule("---") && !is_rule("--"));
    }
}
