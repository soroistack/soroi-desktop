//! Made-up groups for `--demo` and screenshots. Kept in memory, never synced.

use crate::days::today;
use crate::model::{Activity, Entry, EntryInput, GroupRow, Part, Payer, Person, Rows, SplitInput};

struct Demo {
    id: String,
    people: Vec<Person>,
}

fn person(group: &str, n: i64, id: &str, name: &str, you: bool) -> Person {
    Person { id: id.into(), group_id: group.into(), name: name.into(), user_id: you.then(|| "demo-user".into()), position: n, is_you: you }
}

/// `split`: person ids with their value; an empty value list means equal among all people.
#[allow(clippy::too_many_arguments)]
fn entry(g: &Demo, n: usize, title: &str, amount: i64, ago: i64, payer: &str, mode: &str, split: &[(&str, f64)]) -> Entry {
    let parts: Vec<Part> = if split.is_empty() {
        g.people.iter().map(|p| Part { person_id: p.id.clone(), value: 1.0 }).collect()
    } else {
        split.iter().map(|(id, v)| Part { person_id: (*id).into(), value: *v }).collect()
    };
    let input = EntryInput {
        id: format!("{}-e{n}", g.id),
        group_id: g.id.clone(),
        base_revision: None,
        kind: if mode == "payment" { "payment".into() } else { "expense".into() },
        title: title.into(),
        amount,
        day: today(ago),
        note: String::new(),
        payers: vec![Payer { person_id: payer.into(), paid: amount }],
        split: SplitInput { mode: if mode == "payment" { "exact".into() } else { mode.into() }, parts },
    };
    let mut e = input.to_entry().expect("demo entries add up");
    e.created_at = format!("2026-12-01T{:02}:00:00.000Z", 10 + n % 12);
    e.revision = Some(1);
    e
}

fn activity(group: &str, id: &str, who: &str, you: bool, text: &str, changes: &[&str], ago_min: i64) -> Activity {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) - ago_min * 60;
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Civil from days (Howard Hinnant), so the demo needs no date crate.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Activity {
        id: id.into(),
        group_id: group.into(),
        actor_name: who.into(),
        is_you: you,
        via: None,
        kind: "entry_added".into(),
        entry_id: None,
        text: text.into(),
        changes: changes.iter().map(|c| (*c).to_string()).collect(),
        created_at: format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:00.000Z", rest / 3600, rest % 3600 / 60),
    }
}

pub fn rows() -> Rows {
    let mut r = Rows::default();
    let mut add = |id: &str, name: &str, currency: &str, people: &[(&str, &str, bool)]| -> Demo {
        r.groups.push(GroupRow { id: id.into(), name: name.into(), currency: currency.into(), created_at: String::new() });
        let people: Vec<Person> = people.iter().enumerate().map(|(i, (pid, n, you))| person(id, i as i64, pid, n, *you)).collect();
        r.people.extend(people.clone());
        Demo { id: id.into(), people }
    };
    let tartu = add("tartu", "Trip to Tartu", "EUR", &[("m", "Mari", true), ("j", "Jaan", false), ("l", "Liis", false), ("t", "Toomas", false)]);
    let flat = add("flat", "Flat on Kadaka tee", "EUR", &[("fm", "Mari", true), ("fj", "Jaan", false)]);
    let are = add("are", "Ski week in Åre", "SEK", &[("am", "Mari", true), ("aa", "Anna", false), ("ae", "Erik", false), ("ak", "Karl", false)]);
    r.entries = vec![
        entry(&tartu, 1, "Dinner at Aparaaditehas", 11840, 0, "j", "equal", &[]),
        entry(&tartu, 2, "Museum tickets", 4800, 0, "m", "equal", &[("m", 1.0), ("j", 1.0), ("l", 1.0)]),
        entry(&tartu, 3, "Train Tallinn to Tartu", 4760, 1, "l", "equal", &[]),
        entry(&tartu, 4, "Apartment, two nights", 21600, 1, "m", "shares", &[("m", 2.0), ("j", 2.0), ("l", 1.0), ("t", 1.0)]),
        entry(&tartu, 5, "Groceries", 3425, 1, "t", "equal", &[]),
        entry(&tartu, 6, "Toomas paid Mari back", 2000, 0, "t", "payment", &[("m", 2000.0)]),
        entry(&flat, 1, "Rent, December", 80000, 4, "fm", "equal", &[]),
        entry(&flat, 2, "Electricity", 6420, 9, "fj", "equal", &[]),
        entry(&flat, 3, "Internet", 2500, 12, "fm", "equal", &[]),
        entry(&are, 1, "Lift passes", 1_220_000, 20, "aa", "equal", &[]),
        entry(&are, 2, "Cabin", 1_840_000, 22, "am", "equal", &[]),
        entry(&are, 3, "Fondue night", 186_000, 19, "ae", "equal", &[]),
    ];
    r.activity = vec![
        activity("tartu", "a1", "Jaan", false, "added \"Dinner at Aparaaditehas\" (€118.40)", &[], 25),
        activity("tartu", "a2", "Toomas", false, "recorded a payment to Mari (€20.00)", &[], 70),
        activity("tartu", "a3", "Mari", true, "edited \"Museum tickets\"", &["amount €42.00 → €48.00", "split now Mari, Jaan, Liis"], 140),
        activity("tartu", "a4", "Mari", true, "added \"Museum tickets\" (€42.00)", &[], 160),
        activity("tartu", "a5", "Liis", false, "added \"Train Tallinn to Tartu\" (€47.60)", &[], 1500),
        activity("tartu", "a6", "Mari", true, "added \"Apartment, two nights\" (€216.00)", &[], 1520),
        activity("tartu", "a7", "Mari", true, "created the group with Mari, Jaan, Liis, Toomas", &[], 1600),
        activity("flat", "f1", "Mari", true, "added \"Rent, December\" (€800.00)", &[], 5800),
        activity("are", "r1", "Anna", false, "added \"Lift passes\" (SEK 12,200.00)", &[], 28_000),
    ];
    r
}
