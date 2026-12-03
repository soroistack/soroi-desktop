//! Draws the bar for one output. All sizes are logical pixels times the output scale.

pub mod icons;
pub mod paint;
pub mod popup;
pub mod text;

use std::sync::Arc;

use soroi_desktop_theme::Theme;
use tiny_skia::Pixmap;

use crate::format;
use crate::model::{Charge, Link, Model, Urgency};
use crate::settings::{Group, Module, Settings};
use icons::Grid;
use paint::{Rgba, fill, rounded, rounded4};
use text::{Face, Fonts, Line};

const BAR_H: f32 = 38.0;
const PILL_TOP: f32 = 6.0;
const PILL_H: f32 = 28.0;
const RADIUS: f32 = 10.0;
const PAD: f32 = 12.0;
const GAP_IN_GROUP: f32 = 14.0;
const GAP_GROUPS: f32 = 8.0;
const EDGE: f32 = 6.0;
/// The size every other measure here is drawn for. `font_size` in the settings scales them all.
const TEXT_PX: f32 = 13.0;
const ICON: f32 = 15.0;
const ICON_GAP: f32 = 7.0;
const WS_W: f32 = 24.0;
const WS_H: f32 = 22.0;
const TRAY_ICON: f32 = 14.0;
/// App logos are solid and bright. Dimmed, they weigh the same as the outline status icons.
const TRAY_OPACITY: f32 = 0.85;
const TRAY_GAP: f32 = 10.0;

/// Modules that give up their place first when the bar is too narrow. Workspaces always stay.
const DROP_ORDER: [Module; 9] = [
    Module::Calendar,
    Module::Updates,
    Module::Backlight,
    Module::Tray,
    Module::Notifications,
    Module::Network,
    Module::Battery,
    Module::Volume,
    Module::Clock,
];

/// Something the pointer can hover or click.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Module(Module),
    Workspace(i32),
    Tray(String),
}

/// A clickable area, in logical pixels from the left edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub x0: f32,
    pub x1: f32,
    pub target: Target,
}

pub struct Colors {
    pub pill: Rgba,
    pub hover: Rgba,
    pub text: Rgba,
    pub subtle: Rgba,
    pub muted: Rgba,
    pub love: Rgba,
    pub gold: Rgba,
    pub foam: Rgba,
    pub iris: Rgba,
    pub base: Rgba,
    pub overlay: Rgba,
    pub divider: Rgba,
}

impl Colors {
    pub fn of(t: &Theme) -> Colors {
        Colors {
            pill: Rgba::of(t.base),
            hover: Rgba::of(t.hl_low).mix(Rgba::of(t.hl_med), 0.5),
            text: Rgba::of(t.text),
            subtle: Rgba::of(t.subtle),
            muted: Rgba::of(t.muted),
            love: Rgba::of(t.love),
            gold: Rgba::of(t.gold),
            foam: Rgba::of(t.foam),
            iris: Rgba::of(t.iris),
            base: Rgba::of(t.base),
            overlay: Rgba::of(t.overlay),
            divider: Rgba::of(t.hl_med),
        }
    }
}

pub struct Painter {
    pub fonts: Fonts,
    pub colors: Colors,
    pub(crate) zoom: f32,
}

type DrawFn<'a> = Box<dyn Fn(&mut Pixmap, f32, f32) + 'a>;

/// One module, measured. `draw` takes the left edge and the vertical center.
struct Item<'a> {
    module: Module,
    w: f32,
    draw: DrawFn<'a>,
    /// Sub-areas with their own target, as (offset, width, target). Empty means the whole item.
    parts: Vec<(f32, f32, Target)>,
    /// How far the item reaches into the pill's padding when it sits at a pill's end.
    bleed: f32,
}

/// What the pointer is over, so that part gets a hover background.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hover(pub Option<Target>);

impl Painter {
    pub fn new(theme: &Theme, font: Option<&str>, font_size: f32) -> Painter {
        Painter { fonts: Fonts::load(font), colors: Colors::of(theme), zoom: font_size / TEXT_PX }
    }

    /// Bar height in logical pixels.
    pub fn bar_height(&self) -> u32 {
        (BAR_H * self.zoom).round() as u32
    }

    /// Top and height of the pills in logical pixels, where popups attach.
    pub fn pill_span(&self) -> (i32, i32) {
        ((PILL_TOP * self.zoom).round() as i32, (PILL_H * self.zoom).round() as i32)
    }

    /// Draws the bar for `output`, `width` logical pixels wide. Returns the pixmap and the click areas.
    pub fn bar(
        &self,
        model: &Model,
        settings: &Settings,
        output: &str,
        width: u32,
        scale: f32,
        hover: &Hover,
    ) -> (Pixmap, Vec<Hit>) {
        let s = scale * self.zoom;
        let mut pm =
            Pixmap::new((width as f32 * scale).round() as u32, (self.bar_height() as f32 * scale).round() as u32)
                .expect("bar size");
        let mut hits = Vec::new();
        let build = |groups: &[Group]| -> Vec<Vec<Item>> {
            groups
                .iter()
                .map(|g| g.iter().filter_map(|m| self.item(*m, model, output, s)).collect::<Vec<_>>())
                .filter(|g: &Vec<Item>| !g.is_empty())
                .collect()
        };
        let mut left = build(&settings.left);
        let mut right = build(&settings.right);
        let center = build(&settings.center);

        let group_w = |g: &[Item]| pill_width(g, s);
        let row_w = |gs: &[Vec<Item>]| {
            gs.iter().map(|g| group_w(g)).sum::<f32>() + GAP_GROUPS * s * (gs.len().saturating_sub(1)) as f32
        };

        let full = pm.width() as f32;
        // On a narrow screen the sides would overlap. Modules drop out in DROP_ORDER until they fit.
        for m in DROP_ORDER {
            if row_w(&left) + row_w(&right) + (2.0 * EDGE + GAP_GROUPS) * s <= full {
                break;
            }
            for side in [&mut left, &mut right] {
                side.iter_mut().for_each(|g| g.retain(|i| i.module != m));
                side.retain(|g| !g.is_empty());
            }
        }
        let mut x = EDGE * s;
        for g in &left {
            x = self.group(&mut pm, &mut hits, g, x, s, hover) + GAP_GROUPS * s;
        }
        let left_end = x;
        let rw = row_w(&right);
        let mut x = full - EDGE * s - rw;
        let right_start = x;
        for g in &right {
            x = self.group(&mut pm, &mut hits, g, x, s, hover) + GAP_GROUPS * s;
        }

        // The window title gets what is left between the sides, and stays centered when it fits.
        let room = (right_start - left_end - 2.0 * GAP_GROUPS * s).max(0.0);
        let center = if settings.center.iter().flatten().any(|m| *m == Module::Window) {
            let others = row_w(&center);
            let budget = room - others - if others > 0.0 { GAP_GROUPS * s } else { 0.0 };
            build_with_title(self, &settings.center, model, output, s, budget.max(0.0))
        } else {
            center
        };
        let cw = row_w(&center);
        if cw > 0.0 && cw <= room + 1.0 {
            let mut x = ((full - cw) / 2.0).clamp(left_end + GAP_GROUPS * s, right_start - GAP_GROUPS * s - cw);
            for g in &center {
                x = self.group(&mut pm, &mut hits, g, x, s, hover) + GAP_GROUPS * s;
            }
        }
        (pm, hits)
    }

    /// Draws one pill with its items from `x`. Returns the right edge.
    fn group(&self, pm: &mut Pixmap, hits: &mut Vec<Hit>, g: &[Item], x: f32, s: f32, hover: &Hover) -> f32 {
        let c = &self.colors;
        let unit = s / self.zoom;
        let w = pill_width(g, s);
        let (top, h) = (PILL_TOP * s, PILL_H * s);
        if let Some(p) = rounded(x, top, w, h, RADIUS * s) {
            fill(pm, &p, c.pill);
        }
        let cy = top + h / 2.0;
        let mut ix = x + PAD * s - g.first().map_or(0.0, |i| i.bleed);
        for (n, item) in g.iter().enumerate() {
            // A module's hit area reaches halfway into the gaps, so the whole pill is clickable.
            let first = n == 0;
            let last = n + 1 == g.len();
            let h0 = if first { x } else { ix - GAP_IN_GROUP * s / 2.0 };
            let h1 = if last { x + w } else { ix + item.w + GAP_IN_GROUP * s / 2.0 };
            if item.parts.is_empty() {
                let target = Target::Module(item.module);
                if hover.0.as_ref() == Some(&target) {
                    let inset = 3.0 * s;
                    let (x0, x1) = (h0 + inset, h1 - inset);
                    let r = [first, last, last, first].map(|e| if e { (RADIUS - 3.0) * s } else { 6.0 * s });
                    if let Some(p) = rounded4(x0, top + inset, x1 - x0, h - inset * 2.0, r) {
                        fill(pm, &p, c.hover);
                    }
                }
                hits.push(Hit { x0: h0 / unit, x1: h1 / unit, target });
            } else {
                for (off, pw, target) in &item.parts {
                    if hover.0.as_ref() == Some(target) && !matches!(target, Target::Workspace(_)) {
                        let hx = ix + off - 4.0 * s;
                        if let Some(p) = rounded(hx, top + 3.0 * s, pw + 8.0 * s, h - 6.0 * s, 7.0 * s) {
                            fill(pm, &p, c.hover);
                        }
                    }
                    // Workspace buttons already span their full width. Tray icons get a margin, which their gap leaves room for.
                    let grow = if matches!(target, Target::Workspace(_)) { 0.0 } else { 4.0 * s };
                    hits.push(Hit {
                        x0: (ix + off - grow) / unit,
                        x1: (ix + off + pw + grow) / unit,
                        target: target.clone(),
                    });
                }
            }
            if !last {
                let dx = (ix + item.w + GAP_IN_GROUP * s / 2.0).round();
                let path = rounded(dx - 0.5 * s, cy - 6.0 * s, 1.0 * s, 12.0 * s, 0.5 * s);
                if let Some(p) = path {
                    fill(pm, &p, c.divider.alpha(0.8));
                }
            }
            (item.draw)(pm, ix, cy);
            ix += item.w + GAP_IN_GROUP * s;
        }
        x + w
    }

    fn label(&self, text: &str, s: f32) -> Line {
        Line::new(&self.fonts, Face::SemiBold, TEXT_PX * s, text)
    }

    /// An icon followed by text.
    fn icon_text<'a>(
        &'a self,
        module: Module,
        text: String,
        color: Rgba,
        s: f32,
        icon: impl Fn(&mut Pixmap, Grid) + 'a,
    ) -> Item<'a> {
        let line =
            if text.is_empty() { None } else { Some(Line::tabular(&self.fonts, Face::SemiBold, TEXT_PX * s, &text)) };
        let iw = ICON * s;
        let w = iw + line.as_ref().map_or(0.0, |l| ICON_GAP * s + l.width);
        let draw: DrawFn<'a> = Box::new(move |pm, x, cy| {
            icon(pm, Grid::new(x, cy - iw / 2.0, iw));
            if let Some(l) = &line {
                l.draw(pm, x + iw + ICON_GAP * s, baseline(l, cy), color);
            }
        });
        Item { module, w, draw, parts: Vec::new(), bleed: 0.0 }
    }

    fn text_item<'a>(&'a self, module: Module, line: Line, color: Rgba) -> Item<'a> {
        let w = line.width;
        Item {
            module,
            w,
            draw: Box::new(move |pm, x, cy| line.draw(pm, x, baseline(&line, cy), color)),
            parts: Vec::new(),
            bleed: 0.0,
        }
    }

    fn item<'a>(&'a self, m: Module, model: &'a Model, output: &str, s: f32) -> Option<Item<'a>> {
        let c = &self.colors;
        match m {
            Module::Clock => {
                let line = Line::tabular(&self.fonts, Face::SemiBold, TEXT_PX * s, &model.clock);
                Some(self.text_item(m, line, c.text))
            }
            Module::Calendar => {
                let a = model.agenda.as_ref()?;
                let color = match a.urgency {
                    Urgency::Later => c.subtle,
                    Urgency::Soon => c.gold,
                    Urgency::Now => c.iris,
                };
                Some(self.icon_text(m, a.text.clone(), color, s, move |pm, g| icons::calendar(pm, g, color)))
            }
            Module::Workspaces => self.workspaces(model, output, s),
            Module::Window => None,
            Module::Tray => self.tray(model, s),
            Module::Network => {
                let n = model.net.as_ref()?;
                if model.show_speed {
                    let down = format!("↓ {}", format::rate(n.down));
                    let up = format!("↑ {}", format::rate(n.up));
                    let (dl, ul) = (self.label(&down, s), self.label(&up, s));
                    let gap = 10.0 * s;
                    let w = dl.width + gap + ul.width;
                    let (foam, gold) = (c.foam, c.gold);
                    let draw: DrawFn = Box::new(move |pm, x, cy| {
                        dl.draw(pm, x, baseline(&dl, cy), foam);
                        ul.draw(pm, x + dl.width + gap, baseline(&ul, cy), gold);
                    });
                    return Some(Item { module: m, w, draw, parts: Vec::new(), bleed: 0.0 });
                }
                let (text, color) = match &n.link {
                    Link::Wifi { ssid, .. } => (ssid.clone(), c.text),
                    Link::Ethernet => ("Wired".into(), c.text),
                    Link::NoAddress => (format!("{} (no IP)", n.device), c.gold),
                    Link::Disconnected => ("Offline".into(), c.muted),
                };
                let link = n.link.clone();
                let icon_c = if matches!(link, Link::Disconnected) { c.muted } else { c.subtle };
                Some(self.icon_text(m, text, color, s, move |pm, g| match &link {
                    Link::Wifi { signal, .. } => icons::wifi(pm, g, Some(*signal), icon_c),
                    Link::Disconnected => icons::wifi(pm, g, None, icon_c),
                    _ => icons::ethernet(pm, g, icon_c),
                }))
            }
            Module::Battery => {
                let b = model.battery?;
                let charging = matches!(b.charge, Charge::Charging | Charge::Plugged | Charge::Full);
                let level = if charging {
                    c.foam
                } else if b.percent <= 15.0 {
                    c.love
                } else if b.percent <= 30.0 {
                    c.gold
                } else {
                    c.text
                };
                let text = match (model.show_time, b.minutes) {
                    (true, Some(min)) => format::duration(min),
                    _ => format!("{:.0}%", b.percent),
                };
                let tc = if b.percent <= 15.0 && !charging { c.love } else { c.text };
                let (pct, sub) = (b.percent, c.subtle);
                let bolt = matches!(b.charge, Charge::Charging);
                Some(self.icon_text(m, text, tc, s, move |pm, g| icons::battery(pm, g, pct, bolt, sub, level)))
            }
            Module::Backlight => {
                let p = model.backlight?;
                let sub = c.subtle;
                Some(self.icon_text(m, format!("{p}%"), c.text, s, move |pm, g| icons::sun(pm, g, p, sub)))
            }
            Module::Notifications => {
                let n = model.notify?;
                let text = if n.paused && n.waiting > 0 { n.waiting.to_string() } else { String::new() };
                let col = if n.paused { c.muted } else { c.subtle };
                Some(self.icon_text(m, text, c.gold, s, move |pm, g| icons::bell(pm, g, n.paused, col)))
            }
            Module::Volume => {
                let v = model.volume?;
                let (text, tc) =
                    if v.muted { ("Muted".to_string(), c.muted) } else { (format!("{}%", v.percent), c.text) };
                let ic = if v.muted { c.muted } else { c.subtle };
                Some(self.icon_text(m, text, tc, s, move |pm, g| icons::speaker(pm, g, v.percent, v.muted, ic)))
            }
            Module::Updates => {
                let u = model.updates?;
                let total = u.repo + u.aur;
                let text = match (total, u.aur) {
                    (0, _) => String::new(),
                    (_, 0) => u.repo.to_string(),
                    _ => format!("{}/{}", u.repo, u.aur),
                };
                let ic = if total == 0 { c.muted } else { c.gold };
                Some(self.icon_text(m, text, c.text, s, move |pm, g| icons::package(pm, g, ic)))
            }
        }
    }

    fn workspaces<'a>(&'a self, model: &'a Model, output: &str, s: f32) -> Option<Item<'a>> {
        let mon = model.hypr.monitors.iter().find(|m| m.name == output);
        let mut list: Vec<_> = model.hypr.workspaces.iter().filter(|w| w.monitor == output && w.id > 0).collect();
        if list.is_empty() {
            return None;
        }
        list.sort_by_key(|w| w.id);
        let active = mon.map(|m| m.active_workspace);
        let focused = mon.is_some_and(|m| m.focused);
        let c = &self.colors;
        let (bw, bh) = (WS_W * s, WS_H * s);
        let w = bw * list.len() as f32;
        let parts = list.iter().enumerate().map(|(i, ws)| (i as f32 * bw, bw, Target::Workspace(ws.id))).collect();
        let entries: Vec<(String, bool, bool, bool)> =
            list.iter().map(|ws| (ws.name.clone(), Some(ws.id) == active, ws.urgent, ws.windows > 0)).collect();
        let draw: DrawFn = Box::new(move |pm, x, cy| {
            for (i, (name, is_active, urgent, busy)) in entries.iter().enumerate() {
                let bx = x + i as f32 * bw;
                let fill_c = if *urgent {
                    Some(c.love)
                } else if *is_active {
                    Some(if focused { c.divider } else { c.hover })
                } else {
                    None
                };
                if let Some(fc) = fill_c
                    && let Some(p) = rounded(bx + 1.0 * s, cy - bh / 2.0, bw - 2.0 * s, bh, 7.0 * s)
                {
                    fill(pm, &p, fc);
                }
                let tc = if *urgent {
                    c.base
                } else if *is_active {
                    c.text
                } else if *busy {
                    c.subtle
                } else {
                    c.muted
                };
                let l = Line::tabular(&self.fonts, Face::SemiBold, TEXT_PX * s, name);
                l.draw(pm, bx + (bw - l.width) / 2.0, baseline(&l, cy), tc);
            }
        });
        // At a pill's end the active box keeps the same gap to the edge as above and below it.
        let bleed = (PAD - (PILL_H - WS_H) / 2.0 + 1.0) * s;
        Some(Item { module: Module::Workspaces, w, draw, parts, bleed })
    }

    fn tray<'a>(&'a self, model: &'a Model, s: f32) -> Option<Item<'a>> {
        if model.tray.is_empty() {
            return None;
        }
        let (size, gap) = (TRAY_ICON * s, TRAY_GAP * s);
        let n = model.tray.len() as f32;
        let w = size * n + gap * (n - 1.0);
        let parts = model
            .tray
            .iter()
            .enumerate()
            .map(|(i, t)| (i as f32 * (size + gap), size, Target::Tray(t.key.clone())))
            .collect();
        let c = &self.colors;
        let draw: DrawFn = Box::new(move |pm, x, cy| {
            for (i, t) in model.tray.iter().enumerate() {
                let ix = x + i as f32 * (size + gap);
                match &t.icon {
                    Some(icon) => draw_icon(pm, icon, ix, cy - size / 2.0, size),
                    None => {
                        let letter: String = t.title.chars().next().unwrap_or('?').to_uppercase().collect();
                        let l = Line::new(&self.fonts, Face::Bold, 12.0 * s, &letter);
                        if let Some(p) = rounded(ix, cy - size / 2.0, size, size, 4.0 * s) {
                            fill(pm, &p, c.overlay);
                        }
                        l.draw(pm, ix + (size - l.width) / 2.0, baseline(&l, cy), c.subtle);
                    }
                }
                if t.needs_attention {
                    paint::circle(pm, ix + size, cy - size / 2.0, 2.5 * s, c.love);
                }
            }
        });
        Some(Item { module: Module::Tray, w, draw, parts, bleed: 0.0 })
    }
}

fn draw_icon(pm: &mut Pixmap, icon: &Arc<crate::model::Icon>, x: f32, y: f32, size: f32) {
    paint::image(pm, icon, x, y, size, TRAY_OPACITY);
}

/// Builds the center section again with the window title cut to `budget`.
fn build_with_title<'a>(
    p: &'a Painter,
    groups: &[Group],
    model: &'a Model,
    output: &str,
    s: f32,
    budget: f32,
) -> Vec<Vec<Item<'a>>> {
    groups
        .iter()
        .map(|g| {
            g.iter()
                .filter_map(|m| {
                    if *m == Module::Window {
                        let mon = model.hypr.monitors.iter().find(|mo| mo.name == output)?;
                        if mon.title.is_empty() {
                            return None;
                        }
                        let max = (budget - PAD * 2.0 * s).min(900.0 * s);
                        if max < 60.0 * s {
                            return None;
                        }
                        let line = Line::fit(&p.fonts, Face::Medium, TEXT_PX * s, &mon.title, max);
                        let color = if mon.focused { p.colors.text } else { p.colors.subtle };
                        Some(p.text_item(Module::Window, line, color))
                    } else {
                        p.item(*m, model, output, s)
                    }
                })
                .collect::<Vec<_>>()
        })
        .filter(|g| !g.is_empty())
        .collect()
}

/// A pill's width: its items, the padding at both ends less what the end items bleed into it, and the gaps.
fn pill_width(g: &[Item], s: f32) -> f32 {
    let bleed = g.first().map_or(0.0, |i| i.bleed) + g.last().map_or(0.0, |i| i.bleed);
    g.iter().map(|i| i.w).sum::<f32>() + PAD * 2.0 * s - bleed + GAP_IN_GROUP * s * (g.len() as f32 - 1.0)
}

/// The baseline that centers a line's cap height on `cy`.
fn baseline(l: &Line, cy: f32) -> f32 {
    (cy + l.ascent * 0.36).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits_at(width: u32) -> Vec<Hit> {
        let settings = Settings::default();
        let painter = Painter::new(&settings.palette(), settings.font.as_deref(), settings.font_size);
        let mut model = crate::demo::model();
        model.clock = "Monday   30. November 2026   16:57:48".into();
        painter.bar(&model, &settings, crate::demo::OUTPUT, width, 1.0, &Hover::default()).1
    }

    #[test]
    fn wide_bar_shows_every_module() {
        let hits = hits_at(2560);
        for m in [Module::Clock, Module::Calendar, Module::Window, Module::Network, Module::Updates] {
            assert!(hits.iter().any(|h| h.target == Target::Module(m)), "{m:?} missing");
        }
    }

    #[test]
    fn narrow_bar_drops_modules_without_overlap() {
        let mut hits = hits_at(800);
        assert!(hits.iter().any(|h| matches!(h.target, Target::Workspace(_))));
        assert!(!hits.iter().any(|h| h.target == Target::Module(Module::Calendar)));
        hits.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        for w in hits.windows(2) {
            assert!(w[0].x1 <= w[1].x0 + 0.01, "{:?} overlaps {:?}", w[0].target, w[1].target);
        }
    }
}
