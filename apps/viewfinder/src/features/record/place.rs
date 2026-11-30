//! Where the recording controls go. They stay out of the recorded area when the screens have room for that.

/// A rectangle in logical pixels of the global layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    /// Reads `x,y wxh`.
    pub fn parse(geometry: &str) -> Option<Area> {
        let (at, size) = geometry.split_once(' ')?;
        let (x, y) = at.split_once(',')?;
        let (w, h) = size.split_once('x')?;
        Some(Area {
            x: x.trim().parse().ok()?,
            y: y.trim().parse().ok()?,
            w: w.trim().parse().ok()?,
            h: h.trim().parse().ok()?,
        })
    }

    fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    fn right(&self) -> i32 {
        self.x + self.w
    }

    fn bottom(&self) -> i32 {
        self.y + self.h
    }

    fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Index of the screen.
    pub screen: usize,
    /// Top left corner of the pill, relative to that screen.
    pub x: i32,
    pub y: i32,
    /// The pill covers the recorded area, so it must hide while the recording runs.
    pub inside: bool,
}

/// Between the pill and the recorded area.
const GAP: i32 = 14;
/// Between the pill and the screen edge.
const EDGE: i32 = 8;
/// The same, when the pill stands alone at the bottom of a screen.
pub const DOCK: i32 = 24;

/// The screen that holds the middle of the area.
pub fn screen_of(area: &Area, screens: &[Area]) -> Option<usize> {
    screens.iter().position(|s| s.contains(area.center()))
}

/// Below the area, then above, right and left of it. Without room there, on the nearest other screen. With one screen
/// only, at the bottom of the area itself.
pub fn place(area: &Area, screens: &[Area], (w, h): (i32, i32)) -> Option<Place> {
    let home = screen_of(area, screens)?;
    let s = &screens[home];
    let (ax, ay) = (area.x - s.x, area.y - s.y);
    let fit_x = |x: i32| x.clamp(EDGE, (s.w - w - EDGE).max(EDGE));
    let fit_y = |y: i32| y.clamp(EDGE, (s.h - h - EDGE).max(EDGE));
    let mid_x = fit_x(ax + (area.w - w) / 2);
    let low_y = fit_y(ay + area.h - h);
    let outside = |x, y| Place {
        screen: home,
        x,
        y,
        inside: false,
    };
    let below = ay + area.h + GAP;
    if below + h + EDGE <= s.h {
        return Some(outside(mid_x, below));
    }
    let above = ay - GAP - h;
    if above >= EDGE {
        return Some(outside(mid_x, above));
    }
    let right = ax + area.w + GAP;
    if right + w + EDGE <= s.w {
        return Some(outside(right, low_y));
    }
    let left = ax - GAP - w;
    if left >= EDGE {
        return Some(outside(left, low_y));
    }
    let (cx, cy) = s.center();
    let other = (0..screens.len()).filter(|i| *i != home).min_by_key(|i| {
        let (x, y) = screens[*i].center();
        (x - cx).pow(2) + (y - cy).pow(2)
    });
    if let Some(i) = other {
        let o = &screens[i];
        let x = if o.x >= s.right() {
            DOCK
        } else if o.right() <= s.x {
            o.w - w - DOCK
        } else {
            (o.w - w) / 2
        };
        return Some(Place {
            screen: i,
            x,
            y: o.h - h - DOCK,
            inside: false,
        });
    }
    Some(Place {
        screen: home,
        x: mid_x,
        y: s.h - h - DOCK,
        inside: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PILL: (i32, i32) = (340, 48);
    const LEFT: Area = Area {
        x: 0,
        y: 0,
        w: 2560,
        h: 1440,
    };
    const RIGHT: Area = Area {
        x: 2560,
        y: 0,
        w: 2560,
        h: 1440,
    };

    fn area(s: &str) -> Area {
        Area::parse(s).unwrap()
    }

    fn at(geometry: &str, screens: &[Area]) -> Place {
        place(&area(geometry), screens, PILL).unwrap()
    }

    #[test]
    fn geometry_parses() {
        assert_eq!(
            area("-10,20 640x480"),
            Area {
                x: -10,
                y: 20,
                w: 640,
                h: 480
            }
        );
        assert_eq!(Area::parse("bad"), None);
    }

    #[test]
    fn small_areas_get_the_pill_below_then_above() {
        let p = at("2660,100 640x480", &[LEFT, RIGHT]);
        assert_eq!((p.screen, p.x, p.y, p.inside), (1, 250, 594, false));
        let p = at("100,900 640x520", &[LEFT, RIGHT]);
        assert_eq!((p.screen, p.x, p.y), (0, 250, 838));
        let p = at("0,100 100x100", &[LEFT]);
        assert_eq!(p.x, EDGE, "stays on the screen");
    }

    #[test]
    fn tall_areas_get_the_pill_beside_them() {
        let p = at("100,0 800x1440", &[LEFT]);
        assert_eq!((p.x, p.y, p.inside), (914, 1384, false));
        let p = at("1760,0 800x1440", &[LEFT]);
        assert_eq!((p.x, p.y), (1406, 1384));
    }

    #[test]
    fn a_whole_screen_uses_the_next_screen() {
        let p = at("0,0 2560x1440", &[LEFT, RIGHT]);
        assert_eq!((p.screen, p.x, p.y, p.inside), (1, DOCK, 1368, false));
        let p = at("2560,0 2560x1440", &[LEFT, RIGHT]);
        assert_eq!((p.screen, p.x), (0, 2560 - 340 - DOCK));
    }

    #[test]
    fn a_whole_single_screen_hides_the_pill() {
        let p = at("0,0 2560x1440", &[LEFT]);
        assert!(p.inside);
        assert_eq!((p.x, p.y), (1110, 1368));
    }

    #[test]
    fn an_area_off_every_screen_has_no_place() {
        assert_eq!(place(&area("9000,0 10x10"), &[LEFT], PILL), None);
    }
}
