//! Layout math in Hyprland's logical pixels. No hyprctl calls here.

use std::collections::HashMap;

use crate::hypr::model::{Mode, Monitor};

/// What one display should look like. The draft and the live state both use it.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub on: bool,
    pub mode: Mode,
    pub scale: f64,
    pub transform: u8,
    pub x: i32,
    pub y: i32,
    pub vrr: bool,
    pub mirror: Option<String>,
}

impl Setup {
    pub fn of(m: &Monitor) -> Setup {
        Setup {
            on: !m.disabled,
            mode: m.mode,
            scale: m.scale,
            transform: m.transform,
            x: m.x,
            y: m.y,
            vrr: m.vrr,
            mirror: m.mirror_of.clone(),
        }
    }

    /// On and not a mirror, so it takes room in the layout.
    pub fn placed(&self) -> bool {
        self.on && self.mirror.is_none()
    }

    pub fn rect(&self) -> R {
        let (w, h) = logical_size(self.mode, self.scale, self.transform);
        R { x: self.x, y: self.y, w, h }
    }

    /// Same output except the position.
    pub fn same_look(&self, o: &Setup) -> bool {
        self.on == o.on
            && self.mode.same(&o.mode)
            && (self.scale - o.scale).abs() < 0.001
            && self.transform == o.transform
            && self.vrr == o.vrr
            && self.mirror == o.mirror
    }

    pub fn same(&self, o: &Setup) -> bool {
        self.same_look(o) && (!self.placed() || (self.x == o.x && self.y == o.y))
    }
}

pub fn logical_size(mode: Mode, scale: f64, transform: u8) -> (i32, i32) {
    let (w, h) = if transform % 2 == 1 { (mode.h, mode.w) } else { (mode.w, mode.h) };
    let s = if scale > 0.0 { scale } else { 1.0 };
    ((w as f64 / s).round() as i32, (h as f64 / s).round() as i32)
}

/// Scales Hyprland takes as they are: both logical sides come out whole.
pub fn scales_for(mode: Mode) -> Vec<f64> {
    const PRESETS: [f64; 9] = [1.0, 1.25, 1.333_333, 1.5, 1.6, 1.666_667, 1.75, 2.0, 3.0];
    PRESETS
        .into_iter()
        .filter(|&s| {
            let whole = |px: u32| ((px as f64 / s) - (px as f64 / s).round()).abs() < 0.01;
            whole(mode.w) && whole(mode.h)
        })
        .collect()
}

pub fn scale_label(s: f64) -> String {
    let pct = (s * 100.0).round() as i32;
    format!("{pct}%")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl R {
    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn overlaps(&self, o: &R) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }

    /// Shares a piece of edge, so the pointer can cross from one to the other.
    pub fn touches(&self, o: &R) -> bool {
        let span = |a0: i32, a1: i32, b0: i32, b1: i32| a1.min(b1) - a0.max(b0) > 0;
        ((self.right() == o.x || o.right() == self.x) && span(self.y, self.bottom(), o.y, o.bottom()))
            || ((self.bottom() == o.y || o.bottom() == self.y) && span(self.x, self.right(), o.x, o.right()))
    }
}

/// The closest spot to `want` where a `w` by `h` display touches another and overlaps none.
/// Edges and centers within `thr` snap into line with the neighbour.
pub fn snap(w: i32, h: i32, want: (i32, i32), others: &[R], thr: i32) -> (i32, i32) {
    snap_weighted(w, h, want, others, thr, 1)
}

/// `vertical_cost` makes spots above and below cost more, so a fixed-up row stays a row.
fn snap_weighted(w: i32, h: i32, want: (i32, i32), others: &[R], thr: i32, vertical_cost: i64) -> (i32, i32) {
    if others.is_empty() {
        return (0, 0);
    }
    let mut best: Option<((i32, i32), i64)> = None;
    let mut consider = |p: (i32, i32), cost: i64| {
        let r = R { x: p.0, y: p.1, w, h };
        if others.iter().any(|o| o.overlaps(&r)) {
            return;
        }
        let d = ((p.0 - want.0) as i64 * (p.0 - want.0) as i64 + (p.1 - want.1) as i64 * (p.1 - want.1) as i64) * cost;
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((p, d));
        }
    };
    // Slides `v` along the neighbour's edge, then pulls it into line when it is close.
    let slide = |v: i32, start: i32, len: i32, size: i32| -> i32 {
        let min_shared = (size.min(len) / 5).max(1);
        let v = v.clamp(start - size + min_shared, start + len - min_shared);
        let lines = [start, start + len - size, start + (len - size) / 2];
        lines.into_iter().filter(|l| (l - v).abs() <= thr).min_by_key(|l| (l - v).abs()).unwrap_or(v)
    };
    for o in others {
        let y = slide(want.1, o.y, o.h, h);
        consider((o.right(), y), 1);
        consider((o.x - w, y), 1);
        let x = slide(want.0, o.x, o.w, w);
        consider((x, o.bottom()), vertical_cost);
        consider((x, o.y - h), vertical_cost);
    }
    best.map(|(p, _)| p).unwrap_or_else(|| (others.iter().map(R::right).max().unwrap_or(0), 0))
}

/// Shifts the placed displays so the leftmost starts at x 0. Y stays, so turning one screen on
/// does not move the others. Hyprland takes negative y.
pub fn normalize(items: &mut [(String, Setup)]) {
    let Some(min_x) = items.iter().filter(|(_, s)| s.placed()).map(|(_, s)| s.x).min() else { return };
    for (_, s) in items.iter_mut().filter(|(_, s)| s.placed()) {
        s.x -= min_x;
    }
}

/// Fixes overlaps and loose displays after a size change, keeping each one near its spot.
pub fn settle(items: &mut [(String, Setup)]) {
    let mut order: Vec<usize> = (0..items.len()).filter(|&i| items[i].1.placed()).collect();
    order.sort_by_key(|&i| (items[i].1.x, items[i].1.y));
    let mut done: Vec<R> = Vec::new();
    for i in order {
        let r = items[i].1.rect();
        let fits = !done.iter().any(|o| o.overlaps(&r));
        let joined = done.is_empty() || done.iter().any(|o| o.touches(&r));
        if !(fits && joined) {
            let (x, y) = snap_weighted(r.w, r.h, (r.x, r.y), &done, 0, 4);
            items[i].1.x = x;
            items[i].1.y = y;
        }
        done.push(items[i].1.rect());
    }
    normalize(items);
}

/// Placed display names from left to right.
pub fn row_order(items: &[(String, Setup)]) -> Vec<String> {
    let mut v: Vec<&(String, Setup)> = items.iter().filter(|(_, s)| s.placed()).collect();
    v.sort_by(|a, b| (a.1.x, a.1.y).cmp(&(b.1.x, b.1.y)).then(a.0.cmp(&b.0)));
    v.into_iter().map(|(n, _)| n.clone()).collect()
}

/// Swaps a display with its left or right neighbour and lays the row out again. Heights stay.
pub fn reorder(items: &mut [(String, Setup)], name: &str, dir: i32) -> bool {
    let mut order = row_order(items);
    let Some(i) = order.iter().position(|n| n == name) else { return false };
    let j = i as i32 + dir;
    if j < 0 || j as usize >= order.len() {
        return false;
    }
    order.swap(i, j as usize);
    let mut x = 0;
    for n in &order {
        if let Some((_, s)) = items.iter_mut().find(|(m, _)| m == n) {
            s.x = x;
            x += s.rect().w;
        }
    }
    settle(items);
    true
}

/// Puts a display that just turned on at the right end, top aligned with the last one.
pub fn place_at_end(items: &mut [(String, Setup)], name: &str) {
    let others: Vec<R> = items.iter().filter(|(n, s)| n != name && s.placed()).map(|(_, s)| s.rect()).collect();
    let last = others.iter().max_by_key(|r| r.right()).copied();
    if let Some((_, s)) = items.iter_mut().find(|(n, _)| n == name) {
        let (x, y) = last.map_or((0, 0), |r| (r.right(), r.y));
        s.x = x;
        s.y = y;
    }
    settle(items);
}

/// The order to send moves in. Hyprland refuses or shuffles overlapping outputs, so a display whose
/// target is still covered first parks to the right of everything, and moves in once the space is free.
pub fn plan_moves(current: &[(String, R)], targets: &[(String, R)], changed: &dyn Fn(&str) -> bool) -> Vec<(String, i32, i32)> {
    let target: HashMap<&str, R> = targets.iter().map(|(n, r)| (n.as_str(), *r)).collect();
    let mut pos: HashMap<String, R> = current.iter().cloned().collect();
    let mut pending: Vec<String> = targets
        .iter()
        .filter(|(n, r)| pos.get(n) != Some(r) || changed(n))
        .map(|(n, _)| n.clone())
        .collect();
    let mut stage_x = current.iter().chain(targets).map(|(_, r)| r.right()).max().unwrap_or(0).max(0) + 64;
    let mut steps = Vec::new();
    let mut guard = pending.len() * 3 + 4;
    while !pending.is_empty() && guard > 0 {
        guard -= 1;
        let free = |n: &str, pos: &HashMap<String, R>| {
            let t = target[n];
            !pos.iter().any(|(o, r)| o != n && r.overlaps(&t))
        };
        if let Some(i) = pending.iter().position(|n| free(n, &pos)) {
            let n = pending.remove(i);
            let t = target[n.as_str()];
            pos.insert(n.clone(), t);
            steps.push((n, t.x, t.y));
        } else {
            let n = pending.remove(0);
            let t = target[n.as_str()];
            pos.insert(n.clone(), R { x: stage_x, y: 0, ..t });
            steps.push((n.clone(), stage_x, 0));
            stage_x += t.w + 64;
            pending.push(n);
        }
    }
    for n in pending {
        let t = target[n.as_str()];
        steps.push((n, t.x, t.y));
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(w: u32, h: u32) -> Mode {
        Mode { w, h, hz: 60.0 }
    }

    fn setup(w: u32, h: u32, x: i32, y: i32) -> Setup {
        Setup { on: true, mode: mode(w, h), scale: 1.0, transform: 0, x, y, vrr: false, mirror: None }
    }

    #[test]
    fn logical_size_rotates_and_scales() {
        assert_eq!(logical_size(mode(3840, 2160), 1.5, 0), (2560, 1440));
        assert_eq!(logical_size(mode(1920, 1080), 1.0, 1), (1080, 1920));
        assert!(scales_for(mode(2560, 1440)).contains(&1.25));
        assert!(!scales_for(mode(2560, 1440)).contains(&1.5));
        assert!(scales_for(mode(3840, 2160)).contains(&1.5));
    }

    #[test]
    fn snap_touches_and_aligns() {
        let a = R { x: 0, y: 0, w: 2560, h: 1440 };
        // Dropped a bit right of A and slightly low: lands flush right, tops in line.
        assert_eq!(snap(1920, 1080, (2700, 30), &[a], 60), (2560, 0));
        // Dropped under A: lands below, centered when close to center.
        assert_eq!(snap(1920, 1200, (300, 1600), &[a], 60), (320, 1440));
        // Never overlaps.
        let p = snap(1000, 1000, (100, 100), &[a], 0);
        assert!(!R { x: p.0, y: p.1, w: 1000, h: 1000 }.overlaps(&a));
    }

    #[test]
    fn settle_fixes_overlap_after_a_bigger_mode() {
        let mut items = vec![("A".to_string(), setup(3840, 2160, 0, 0)), ("B".to_string(), setup(1920, 1080, 1920, 0))];
        settle(&mut items);
        assert_eq!((items[1].1.x, items[1].1.y), (3840, 0));
    }

    #[test]
    fn reorder_swaps_and_retiles() {
        let mut items = vec![("A".to_string(), setup(2560, 1440, 0, 0)), ("B".to_string(), setup(1920, 1200, 2560, 0))];
        assert!(reorder(&mut items, "B", -1));
        assert_eq!((items[1].1.x, items[0].1.x), (0, 1920));
        assert!(!reorder(&mut items, "B", -1));
    }

    #[test]
    fn plan_parks_a_display_when_swapping() {
        let a = R { x: 0, y: 0, w: 2560, h: 1440 };
        let b = R { x: 2560, y: 0, w: 2560, h: 1440 };
        let current = vec![("A".to_string(), a), ("B".to_string(), b)];
        let targets = vec![("A".to_string(), R { x: 2560, ..a }), ("B".to_string(), R { x: 0, ..b })];
        let steps = plan_moves(&current, &targets, &|_| false);
        assert_eq!(steps, vec![("A".to_string(), 5184, 0), ("B".to_string(), 0, 0), ("A".to_string(), 2560, 0)]);
    }

    #[test]
    fn plan_sends_mode_only_changes() {
        let a = R { x: 0, y: 0, w: 1920, h: 1080 };
        let steps = plan_moves(&[("A".into(), a)], &[("A".into(), a)], &|n| n == "A");
        assert_eq!(steps, vec![("A".to_string(), 0, 0)]);
    }
}
