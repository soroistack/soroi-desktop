//! Made-up notifications for screenshots. The times move with the clock, so "Today" is always today.

use std::collections::BTreeMap;

use crate::format;
use crate::model::{Note, Rule, Server, Snapshot, Urgency};

pub struct Demo {
    start: i64,
}

const NOTES: &[(&str, &str, &str, i64, Urgency)] = &[
    ("Calendar", "Design review in 10 minutes", "Room 3 and on Meet. Bring the onboarding flow.", 2, Urgency::Normal),
    ("Messages", "Mari Tamm", "Are we still on for lunch? I booked the table at 12:30.", 9, Urgency::Normal),
    ("Battery", "Battery low", "12% left. Plug in the charger soon.", 24, Urgency::Critical),
    ("Viewfinder", "Screenshot copied", "Saved to ~/Pictures/2026-11-30T14:02:11-screenshot.png", 41, Urgency::Low),
    ("Messages", "Jaan Kask", "Pushed the fix. CI is green, can you take a look?", 75, Urgency::Normal),
    ("Upkeep", "14 updates ready", "linux 6.18.2, mesa 25.3.1, firefox 146.0 and 11 more", 130, Urgency::Normal),
    ("Music", "Now playing", "Nils Frahm, Says", 190, Urgency::Low),
    ("Mail", "Your order has shipped", "Tracking code EE123456789. It arrives on Thursday.", 26 * 60, Urgency::Normal),
    ("Messages", "Kadri Saar", "Thanks for the notes, I will update the draft tonight.", 27 * 60 + 10, Urgency::Normal),
    ("Calendar", "Dentist tomorrow at 09:00", "Tallinna Hambakliinik, Narva mnt 12", 28 * 60, Urgency::Normal),
    ("Uplink", "Connected to Kodu-5G", "Wi-Fi, signal 82%", 30 * 60, Urgency::Low),
    (
        "Backups",
        "Backup failed",
        "The disk Archive is not mounted. The next try is in one hour.",
        52 * 60,
        Urgency::Critical,
    ),
    ("Mail", "Invoice 2026-114 paid", "149.00 EUR from Puit ja Kivi OÜ", 3 * 24 * 60, Urgency::Normal),
    ("Music", "Now playing", "Ólafur Arnalds, Saman", 3 * 24 * 60 + 40, Urgency::Low),
];

impl Demo {
    pub fn new() -> Demo {
        Demo { start: format::now() }
    }

    pub fn sample(&mut self) -> Snapshot {
        let now = format::now().max(self.start);
        let notes = NOTES
            .iter()
            .enumerate()
            .map(|(i, &(app, summary, body, min_ago, urgency))| Note {
                key: format!("demo-{i}"),
                dunst_id: (NOTES.len() - i) as i64,
                app: app.into(),
                summary: summary.into(),
                body: body.into(),
                urgency,
                category: if app == "Messages" { "im.received".into() } else { String::new() },
                icon: String::new(),
                stack_tag: String::new(),
                urls: String::new(),
                at: now - min_ago * 60,
                live: i < 9,
            })
            .collect();
        let mut rules = BTreeMap::new();
        rules.insert("Music".into(), Rule::Silent);
        rules.insert("Slack".into(), Rule::Block);
        Snapshot {
            notes,
            rules,
            server: Server { name: "dunst".into(), version: "1.13.2".into(), paused: false, displayed: 1, waiting: 0 },
            error: None,
            system_theme: None,
        }
    }
}
