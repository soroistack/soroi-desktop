//! Made-up popups: `tidings popups <out.png>` draws them to a file without Wayland, for the README.

use std::time::Instant;

use tiny_skia::{Pixmap, PixmapPaint, Transform};

use super::core::{Core, Incoming};
use super::draw::{CARD_W, GAP, Hit, Painter, SHADOW};
use crate::model::{Rule, Urgency};
use crate::theme::Theme;

pub fn samples() -> Vec<Incoming> {
    let base = || Incoming { expire: 0, ..Incoming::default() };
    let pair = |k: &str, l: &str| (k.to_string(), l.to_string());
    vec![
        Incoming {
            app: "Volume".into(),
            summary: "Built-in speakers".into(),
            value: Some(64),
            tag: "volume".into(),
            osd: true,
            ..base()
        },
        Incoming {
            app: "Battery".into(),
            summary: "Battery low".into(),
            body: "12% left. Plug in the charger soon.".into(),
            urgency: Some(Urgency::Critical),
            ..base()
        },
        Incoming {
            app: "Calendar".into(),
            summary: "Design review in 10 minutes".into(),
            body: "Room 3 and on Meet. Bring the onboarding flow.".into(),
            actions: vec![pair("join", "Join call"), pair("snooze", "Snooze")],
            ..base()
        },
        Incoming {
            app: "Messages".into(),
            summary: "Mari Tamm".into(),
            body: "Are we still on for lunch? I booked the table at 12:30, and Jaan joins us after the meeting.".into(),
            actions: vec![pair("default", "Open"), pair("reply", "Reply")],
            ..base()
        },
    ]
}

/// The sample popups as one transparent image. The second card shows its hover state.
pub fn draw(theme: Theme, s: f32) -> Option<Pixmap> {
    let mut core = Core::default();
    for n in samples() {
        core.notify(n, Rule::Show, Instant::now(), 0);
    }
    let painter = Painter::new(theme);
    let cards: Vec<_> = core
        .popups
        .iter()
        .enumerate()
        .map(|(i, p)| painter.card(p, (i == 1).then(|| Hit::Button("join".into())).as_ref(), s))
        .collect::<Option<_>>()?;
    let h: f32 = cards.iter().map(|c| c.h + GAP).sum::<f32>() - GAP + SHADOW * 2.0;
    let mut out = Pixmap::new(((CARD_W + SHADOW * 2.0) * s) as u32, (h * s).ceil() as u32)?;
    let mut y = 0.0;
    for c in &cards {
        out.draw_pixmap(0, (y * s) as i32, c.pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        y += c.h + GAP;
    }
    Some(out)
}
