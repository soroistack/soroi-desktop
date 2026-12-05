//! Made-up mails for `--demo`, written into a fresh temp folder so screenshots never show real mail.

use std::path::PathBuf;

use crate::format;
use crate::store::Store;

struct Demo {
    from: &'static str,
    to: &'static str,
    subject: &'static str,
    text: &'static str,
    html: Option<&'static str>,
    file: Option<(&'static str, &'static str)>,
    minutes_ago: i64,
    read: bool,
}

const MAILS: &[Demo] = &[
    Demo {
        from: "Harbour Books <orders@harbourbooks.test>",
        to: "Mari Tamm <mari.tamm@example.test>",
        subject: "Order #10482 is on its way",
        text: "Hi Mari,\n\nYour order #10482 left our warehouse today. It should reach the Kalamaja parcel locker on Thursday.\n\nTracking code: EE204918372\n\n  1 x The Sea Around Us          14.90 EUR\n  1 x Field Guide to Baltic Birds 22.50 EUR\n  Shipping                        3.49 EUR\n  Total                          40.89 EUR\n\nThanks for reading with us,\nHarbour Books",
        html: Some(
            "<html><body style=\"font-family:Georgia,serif;background:#f4efe6;padding:32px\"><div style=\"max-width:520px;margin:auto;background:#fff;padding:32px;border-radius:12px\"><h1 style=\"font-size:22px\">Your order is on its way</h1><p>Hi Mari,</p><p>Your order <b>#10482</b> left our warehouse today. It should reach the Kalamaja parcel locker on Thursday.</p><p><a href=\"https://harbourbooks.test/track/EE204918372\">Track EE204918372</a></p></div></body></html>",
        ),
        file: None,
        minutes_ago: 2,
        read: false,
    },
    Demo {
        from: "Fieldnote <no-reply@fieldnote.test>",
        to: "jaan.kask@example.test",
        subject: "Your sign-in code is 482193",
        text: "Your sign-in code is 482193.\n\nIt works for 10 minutes. If you did not try to sign in, you can ignore this mail.",
        html: None,
        file: None,
        minutes_ago: 9,
        read: false,
    },
    Demo {
        from: "Ledgerline Billing <billing@ledgerline.test>",
        to: "Accounts <accounts@northwind-studio.test>",
        subject: "Invoice INV-2041 for November",
        text: "Hello,\n\nInvoice INV-2041 for November is attached. The amount of 1,240.00 EUR is due on 19 December.\n\nLedgerline",
        html: None,
        file: Some(("INV-2041.pdf", "application/pdf")),
        minutes_ago: 26,
        read: false,
    },
    Demo {
        from: "Tidewater Clinic <bookings@tidewater.test>",
        to: "Liis Saar <liis.saar@example.test>",
        subject: "Reminder: dentist tomorrow at 09:30",
        text: "Hi Liis,\n\nThis is a reminder of your visit tomorrow at 09:30 with Dr. Rebane, room 4.\n\nTo move the time, reply to this mail or call +372 600 1234.",
        html: None,
        file: None,
        minutes_ago: 64,
        read: true,
    },
    Demo {
        from: "Fieldnote <no-reply@fieldnote.test>",
        to: "jaan.kask@example.test",
        subject: "Reset your password",
        text: "Someone asked to reset the password for jaan.kask@example.test.\n\nOpen this link to choose a new one:\nhttps://fieldnote.test/reset/7f3a9c\n\nThe link works for one hour.",
        html: None,
        file: None,
        minutes_ago: 180,
        read: true,
    },
    Demo {
        from: "Contact form <web@northwind-studio.test>",
        to: "hello@northwind-studio.test",
        subject: "New message from Andres Pihl",
        text: "Name: Andres Pihl\nE-mail: andres@pihl-ehitus.test\nPhone: +372 5123 4567\n\nHello, we are looking for someone to redo our company site in spring. Could you send a rough price?",
        html: None,
        file: None,
        minutes_ago: 60 * 26,
        read: true,
    },
    Demo {
        from: "Harbour Books <news@harbourbooks.test>",
        to: "Mari Tamm <mari.tamm@example.test>",
        subject: "Twelve new books for long winter evenings",
        text: "Our winter list is here: twelve books picked by the shop team, from sea stories to Nordic cookbooks.",
        html: None,
        file: None,
        minutes_ago: 60 * 50,
        read: true,
    },
];

fn build(d: &Demo, at: i64) -> String {
    let (y, m, day, h, mi, s, off) = format::local(at / 1000);
    let dow = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][((at / 86_400_000 + 4) % 7) as usize];
    let mon = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize - 1];
    let zone = format!("{}{:02}{:02}", if off < 0 { '-' } else { '+' }, off.abs() / 3600, off.abs() % 3600 / 60);
    let mut out = format!(
        "From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {dow}, {day} {mon} {y} {h:02}:{mi:02}:{s:02} {zone}\r\nMessage-ID: <{at}@demo.test>\r\nMIME-Version: 1.0\r\n",
        d.from, d.to, d.subject
    );
    let text = d.text.replace('\n', "\r\n");
    match (d.html, d.file) {
        (None, None) => out.push_str(&format!("Content-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n")),
        (Some(html), _) => out.push_str(&format!(
            "Content-Type: multipart/alternative; boundary=\"alt\"\r\n\r\n--alt\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n--alt\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n--alt--\r\n"
        )),
        (None, Some((name, ctype))) => out.push_str(&format!(
            "Content-Type: multipart/mixed; boundary=\"mix\"\r\n\r\n--mix\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n--mix\r\nContent-Type: {ctype}; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--mix--\r\n",
            crate::store::base64(&[b'%'; 46_000])
        )),
    }
    out
}

/// A temp folder with the demo mails in it.
pub fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mailroom-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let st = Store::open(dir.clone());
    let now = format::now_ms();
    for d in MAILS.iter().rev() {
        let at = now - d.minutes_ago * 60_000;
        let to = d.to.rsplit_once('<').map_or(d.to, |(_, a)| a.trim_end_matches('>'));
        let from = d.from.rsplit_once('<').map_or(d.from, |(_, a)| a.trim_end_matches('>'));
        let _ = st.save_at(build(d, at).as_bytes(), from, &[to.to_string()], 0, at, d.read);
    }
    dir
}
