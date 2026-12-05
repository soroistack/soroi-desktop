//! CSV per group, like the web app's export: one row per entry, oldest first, with one column per
//! person for what the entry did to their balance. The last row holds each balance.

use crate::model::Group;
use crate::money::amount_text;

fn field(v: &str) -> String {
    if v.contains([',', '"', '\n']) { format!("\"{}\"", v.replace('"', "\"\"")) } else { v.to_string() }
}

pub fn entries_csv(g: &Group) -> String {
    let money = |m: i64| amount_text(m, &g.currency);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut head: Vec<String> = ["Date", "Description", "Kind", "Amount", "Currency"].map(String::from).to_vec();
    head.extend(g.people.iter().map(|p| p.name.clone()));
    rows.push(head);
    for e in g.entries.iter().rev() {
        let mut row = vec![e.day.clone(), e.title.clone(), e.kind.clone(), money(e.amount), g.currency.clone()];
        row.extend(g.people.iter().map(|p| {
            money(e.shares.iter().find(|s| s.person_id == p.id).map_or(0, |s| s.paid - s.owed))
        }));
        rows.push(row);
    }
    let balances = g.balances();
    let mut last = vec![String::new(), "Balance".into(), String::new(), String::new(), g.currency.clone()];
    last.extend(balances.iter().map(|b| money(b.1)));
    rows.push(last);
    rows.iter().map(|r| r.iter().map(|v| field(v)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\n")
}

/// A file name for the group: "trip-to-tartu.csv".
pub fn file_name(g: &Group) -> String {
    let mut s = String::new();
    for c in g.name.to_lowercase().chars() {
        if c.is_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') {
            s.push('-');
        }
    }
    let s = s.trim_matches('-');
    format!("{}.csv", if s.is_empty() { "split" } else { s })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{rent, rows};
    use crate::model::{Mutation, view};

    #[test]
    fn writes_entries_and_balances() {
        let mut input = rent("e", 1001);
        input.title = "Rent, December".into();
        let mut g = view(&rows(), &[Mutation::save(&input)], &[], None).remove(0);
        let csv = entries_csv(&g);
        assert_eq!(
            csv,
            "Date,Description,Kind,Amount,Currency,Mari,Jaan\n2026-12-01,\"Rent, December\",expense,10.01,EUR,5.00,-5.00\n,Balance,,,EUR,5.00,-5.00"
        );
        g.name = "Trip to Tartu!".into();
        assert_eq!(file_name(&g), "trip-to-tartu.csv");
    }
}
