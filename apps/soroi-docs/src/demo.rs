//! Made-up documents for `--demo` and screenshots. Nothing here is saved.

use std::sync::Arc;

use serde_json::json;

use crate::doc::{Align, Block, Doc, Kind, Para, Style};
use crate::model::{Document, now_ms};

/// A paragraph from text where `**bold**` and `_italic_` mark styled runs.
fn p(kind: Kind, text: &str) -> Block {
    let mut para = Para::new(kind);
    let mut bold = false;
    let mut italic = false;
    let mut rest = text;
    while !rest.is_empty() {
        let next = [rest.find("**"), rest.find('_')].into_iter().flatten().min().unwrap_or(rest.len());
        let st = Style { bold, italic, ..Style::default() };
        let at = para.len();
        para.insert(at, &rest[..next], &st);
        rest = &rest[next..];
        if let Some(r) = rest.strip_prefix("**") {
            bold = !bold;
            rest = r;
        } else if let Some(r) = rest.strip_prefix('_') {
            italic = !italic;
            rest = r;
        }
    }
    Block::Para(para)
}

fn item(text: &str, ordered: bool, depth: u8) -> Block {
    p(Kind::Item { ordered, depth, start: 1 }, text)
}

fn cell(header: bool, text: &str) -> serde_json::Value {
    json!({
        "type": if header { "tableHeader" } else { "tableCell" },
        "attrs": { "colspan": 1, "rowspan": 1, "colwidth": null },
        "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }]
    })
}

fn table(rows: &[&[&str]]) -> Block {
    let rows: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| json!({ "type": "tableRow", "content": r.iter().map(|t| cell(i == 0, t)).collect::<Vec<_>>() }))
        .collect();
    Block::Other(Arc::new(json!({ "type": "table", "content": rows })))
}

fn doc(title: &str, hours_ago: u64, blocks: Vec<Block>) -> Document {
    let mut d = Document::new(title);
    d.doc = Doc { blocks };
    d.updated = now_ms().saturating_sub(hours_ago * 3_600_000);
    d
}

pub fn documents() -> Vec<Document> {
    let mut title = p(Kind::Heading(1), "Offer: new booking site for Tammsaare Dental");
    if let Block::Para(t) = &mut title {
        t.align = Some(Align::Left);
    }
    let mut signed = p(Kind::Paragraph, "Tallinn, 6 December 2026");
    if let Block::Para(s) = &mut signed {
        s.align = Some(Align::Right);
        s.restyle(0, usize::MAX, &|st| st.color = Some(Arc::from("#5b5e66")));
    }
    let offer = doc(
        "Offer: Tammsaare Dental booking site",
        1,
        vec![
            title,
            signed,
            p(Kind::Paragraph, "Dear Liis,"),
            p(
                Kind::Paragraph,
                "Thank you for the meeting on Tuesday. Below is our offer for the new booking site. Patients book a time in **three steps**, get a reminder by text message, and can move the time themselves until _24 hours_ before the visit.",
            ),
            p(Kind::Heading(2), "What we build"),
            item("Booking page with free times for each dentist", false, 0),
            item("Text message and e-mail reminders", false, 0),
            item("Admin view for the front desk", false, 0),
            item("Move and cancel bookings", false, 1),
            item("Block holidays and training days", false, 1),
            p(Kind::Heading(2), "Price and timeline"),
            table(&[&["Phase", "Weeks", "Price"], &["Design and plan", "2", "3 200 €"], &["Build and test", "5", "9 800 €"], &["Launch and training", "1", "1 400 €"]]),
            p(Kind::Paragraph, "All prices are without VAT. We invoice each phase when it ends."),
            p(Kind::Heading(2), "Next steps"),
            item("Confirm the offer by 20 December", true, 0),
            item("Kick-off meeting in the first week of January", true, 0),
            item("First design review two weeks later", true, 0),
            p(Kind::Quote, "\u{201c}We want patients to book a time faster than they find our phone number.\u{201d} (Liis, clinic manager)"),
            p(Kind::Paragraph, "Best regards,\nJaan Tamm"),
        ],
    );
    let notes = doc(
        "Team meeting 2 December",
        26,
        vec![
            p(Kind::Heading(1), "Team meeting 2 December"),
            p(Kind::Paragraph, "**Present:** Mari, Jaan, Liis, Peeter"),
            p(Kind::Heading(3), "Decisions"),
            item("Move the release to Monday 9 December", false, 0),
            item("Jaan owns the database upgrade", false, 0),
            p(Kind::Heading(3), "Open questions"),
            item("Do we need a second test server?", false, 0),
            item("Who answers support e-mail over the holidays?", false, 0),
        ],
    );
    let letter = doc(
        "Lease notice",
        24 * 5,
        vec![
            p(Kind::Paragraph, "To: Kadriorg Property OÜ"),
            p(Kind::Heading(2), "Notice to end the lease"),
            p(Kind::Paragraph, "I end the lease of the flat at Koidula 12-4 from 31 January 2027. The keys will be at the office on the last day."),
            Block::PageBreak,
            p(Kind::Heading(3), "Appendix: meter readings"),
            p(Kind::Code { language: None }, "electricity  48 211 kWh\nwater cold     312.4 m³\nwater hot      198.0 m³"),
        ],
    );
    let empty = doc("Ideas for 2027", 24 * 12, vec![p(Kind::Paragraph, "Start a newsletter. Learn to sail. Write less, ship more.")]);
    vec![offer, notes, letter, empty]
}
