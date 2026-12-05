//! Rows as the web app's `sync.pull` sends them, and the writes waiting for `sync.push`.
//! The server copy is the truth. What the window shows is the server copy with the waiting writes
//! put on top (`view`), so an offline expense shows at once and counts in the balances.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::money::{self, Mode};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRow {
    pub id: String,
    pub name: String,
    pub currency: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub group_id: String,
    pub name: String,
    pub user_id: Option<String>,
    #[serde(default)]
    pub position: i64,
    #[serde(default)]
    pub is_you: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub group_id: String,
    /// "expense" or "payment".
    pub kind: String,
    pub title: String,
    pub amount: i64,
    /// "2026-12-04".
    pub day: String,
    pub split_mode: String,
    #[serde(default)]
    pub note: String,
    /// Grows with every save on the server. An edit names the revision it was made on.
    #[serde(default)]
    pub revision: Option<i64>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub deleted_at: Option<String>,
    pub shares: Vec<Share>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub person_id: String,
    pub paid: i64,
    pub owed: i64,
    pub weight: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: String,
    pub group_id: String,
    #[serde(default)]
    pub actor_name: String,
    #[serde(default)]
    pub is_you: bool,
    pub via: Option<String>,
    pub kind: String,
    pub entry_id: Option<String>,
    pub text: String,
    #[serde(default)]
    pub changes: Vec<String>,
    pub created_at: String,
}

/// What `sync.pull` sends. With `full` the app replaces its copy; else it upserts the rows.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pull {
    pub cursor: String,
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub groups: Vec<GroupRow>,
    #[serde(default)]
    pub people: Vec<Person>,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub activity: Vec<Activity>,
    #[serde(default)]
    pub removed: Removed,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Removed {
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub people: Vec<String>,
    #[serde(default)]
    pub entries: Vec<String>,
}

/// The server's rows as this app last saw them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rows {
    #[serde(default)]
    pub groups: Vec<GroupRow>,
    #[serde(default)]
    pub people: Vec<Person>,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub activity: Vec<Activity>,
}

/// The newest activity rows kept per group.
const ACTIVITY_KEPT: usize = 100;

fn upsert<T: Clone>(list: &mut Vec<T>, rows: Vec<T>, id: impl Fn(&T) -> &str) {
    for row in rows {
        match list.iter_mut().find(|x| id(x) == id(&row)) {
            Some(old) => *old = row,
            None => list.push(row),
        }
    }
}

impl Rows {
    /// Takes in a pull. A row can come twice; the newer copy wins.
    pub fn merge(&mut self, p: Pull) {
        if p.full {
            *self = Rows { groups: p.groups, people: p.people, entries: p.entries, activity: p.activity };
        } else {
            upsert(&mut self.groups, p.groups, |g| &g.id);
            upsert(&mut self.people, p.people, |x| &x.id);
            upsert(&mut self.entries, p.entries, |e| &e.id);
            upsert(&mut self.activity, p.activity, |a| &a.id);
        }
        let gone = &p.removed;
        self.groups.retain(|g| !gone.groups.contains(&g.id));
        self.people.retain(|x| !gone.people.contains(&x.id) && !gone.groups.contains(&x.group_id));
        self.entries.retain(|e| !gone.entries.contains(&e.id) && !gone.groups.contains(&e.group_id));
        self.activity.retain(|a| !gone.groups.contains(&a.group_id));
        self.activity.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        let mut seen: Vec<(String, usize)> = Vec::new();
        self.activity.retain(|a| match seen.iter_mut().find(|s| s.0 == a.group_id) {
            Some(s) => {
                s.1 += 1;
                s.1 <= ACTIVITY_KEPT
            }
            None => {
                seen.push((a.group_id.clone(), 1));
                true
            }
        });
    }

    /// The signed-in user's id, from a person the server marked as you.
    pub fn me(&self) -> Option<String> {
        self.people.iter().find(|p| p.is_you).and_then(|p| p.user_id.clone())
    }
}

/// The input of an `entry.save` write.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryInput {
    pub id: String,
    pub group_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<i64>,
    pub kind: String,
    pub title: String,
    pub amount: i64,
    pub day: String,
    #[serde(default)]
    pub note: String,
    pub payers: Vec<Payer>,
    pub split: SplitInput,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payer {
    pub person_id: String,
    pub paid: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitInput {
    pub mode: String,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub person_id: String,
    pub value: f64,
}

impl EntryInput {
    /// The entry as the server will save it. Err when the split does not work out.
    pub fn to_entry(&self) -> Result<Entry, String> {
        let mode = Mode::from_key(&self.split.mode);
        let values: Vec<f64> = self.split.parts.iter().map(|p| p.value).collect();
        let owed = money::split_owed(self.amount, mode, &values)?;
        let paid: Vec<i64> = self.payers.iter().map(|p| p.paid).collect();
        if let Some(e) = money::check_payers(self.amount, &paid) {
            return Err(e.into());
        }
        let mut shares: Vec<Share> = Vec::new();
        let row = |shares: &mut Vec<Share>, id: &str| -> usize {
            if let Some(i) = shares.iter().position(|s| s.person_id == id) {
                return i;
            }
            shares.push(Share { person_id: id.to_string(), paid: 0, owed: 0, weight: None });
            shares.len() - 1
        };
        for p in &self.payers {
            let i = row(&mut shares, &p.person_id);
            shares[i].paid = p.paid;
        }
        for (part, o) in self.split.parts.iter().zip(owed) {
            let i = row(&mut shares, &part.person_id);
            shares[i].owed = o;
            shares[i].weight = match mode {
                Mode::Percent | Mode::Shares => Some(part.value),
                Mode::Equal => Some(1.0),
                Mode::Exact => None,
            };
        }
        let title = self.title.trim();
        Ok(Entry {
            id: self.id.clone(),
            group_id: self.group_id.clone(),
            kind: self.kind.clone(),
            title: if title.is_empty() { "Payment".into() } else { title.to_string() },
            amount: self.amount,
            day: self.day.clone(),
            split_mode: if self.kind == "payment" { "exact".into() } else { self.split.mode.clone() },
            note: self.note.trim().to_string(),
            revision: None,
            created_at: String::new(),
            deleted_at: None,
            shares,
        })
    }
}

/// A write made here that the web app has not taken yet: one `sync.push` mutation.
/// `id` is made here, so a resent write is saved once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mutation {
    pub id: String,
    pub op: String,
    pub input: Value,
}

impl Mutation {
    pub fn new(op: &str, input: Value) -> Mutation {
        Mutation { id: crate::ids::uuid(), op: op.into(), input }
    }

    pub fn save(input: &EntryInput) -> Mutation {
        Mutation::new("entry.save", serde_json::to_value(input).unwrap_or(Value::Null))
    }

    fn s(&self, key: &str) -> &str {
        self.input[key].as_str().unwrap_or("")
    }

    /// The entry this write is about, if any.
    pub fn entry_id(&self) -> &str {
        match self.op.as_str() {
            "entry.save" => self.s("id"),
            "entry.delete" | "entry.restore" => self.s("entryId"),
            _ => "",
        }
    }

    /// The group, when the write names it. People writes name the person only.
    pub fn group_id(&self) -> &str {
        match self.op.as_str() {
            "group.create" => self.s("id"),
            _ => self.s("groupId"),
        }
    }
}

/// Adds a write to the queue. An entry has at most one waiting save: a second edit replaces the
/// first and keeps the revision the first was made on.
pub fn enqueue(queue: &mut Vec<Mutation>, m: Mutation) {
    if m.op == "entry.save"
        && let Some(old) = queue.iter_mut().find(|o| o.op == "entry.save" && o.entry_id() == m.entry_id())
    {
        let base = old.input.get("baseRevision").cloned();
        old.input = m.input;
        match base {
            Some(b) => old.input["baseRevision"] = b,
            None => {
                if let Some(o) = old.input.as_object_mut() {
                    o.remove("baseRevision");
                }
            }
        }
        return;
    }
    queue.push(m);
}

/// A group as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub people: Vec<Person>,
    /// Live entries, newest day first.
    pub entries: Vec<Entry>,
    /// Newest first.
    pub activity: Vec<Activity>,
}

/// Puts the waiting writes on a copy of the rows. `me` marks people linked to the signed-in user;
/// `trash` holds entries deleted here, so Undo can show them before the server answers.
pub fn apply(rows: &Rows, queue: &[Mutation], me: Option<&str>, trash: &[Entry]) -> Rows {
    let mut r = rows.clone();
    for m in queue {
        let input = &m.input;
        let s = |k: &str| input[k].as_str().unwrap_or("").to_string();
        let user = |v: &Value| v["userId"].as_str().map(String::from);
        match m.op.as_str() {
            "group.create" => {
                let id = s("id");
                r.groups.push(GroupRow { id: id.clone(), name: s("name"), currency: s("currency"), created_at: String::new() });
                for (i, p) in input["people"].as_array().map(Vec::as_slice).unwrap_or_default().iter().enumerate() {
                    let user_id = user(p);
                    r.people.push(Person {
                        id: p["id"].as_str().unwrap_or("").into(),
                        group_id: id.clone(),
                        name: p["name"].as_str().unwrap_or("").into(),
                        is_you: me.is_some() && user_id.as_deref() == me,
                        user_id,
                        position: i as i64,
                    });
                }
            }
            "group.update" => {
                if let Some(g) = r.groups.iter_mut().find(|g| g.id == s("groupId"))
                    && let Some(name) = input["name"].as_str()
                {
                    g.name = name.to_string();
                }
            }
            "group.delete" => {
                let id = s("groupId");
                r.groups.retain(|g| g.id != id);
                r.people.retain(|p| p.group_id != id);
                r.entries.retain(|e| e.group_id != id);
            }
            "person.add" => {
                let group_id = s("groupId");
                let position = r.people.iter().filter(|p| p.group_id == group_id).map(|p| p.position + 1).max().unwrap_or(0);
                let user_id = user(input);
                r.people.push(Person { id: s("id"), group_id, name: s("name"), is_you: me.is_some() && user_id.as_deref() == me, user_id, position });
            }
            "person.remove" => r.people.retain(|p| p.id != s("personId")),
            "entry.save" => {
                let Ok(input) = serde_json::from_value::<EntryInput>(input.clone()) else { continue };
                let Ok(mut entry) = input.to_entry() else { continue };
                match r.entries.iter_mut().find(|e| e.id == entry.id) {
                    Some(old) => {
                        entry.created_at = old.created_at.clone();
                        entry.revision = old.revision;
                        *old = entry;
                    }
                    None => r.entries.push(entry),
                }
            }
            "entry.delete" => {
                if let Some(e) = r.entries.iter_mut().find(|e| e.id == s("entryId")) {
                    e.deleted_at = Some("here".into());
                }
            }
            "entry.restore" => {
                let id = s("entryId");
                match r.entries.iter_mut().find(|e| e.id == id) {
                    Some(e) => e.deleted_at = None,
                    None => {
                        if let Some(e) = trash.iter().find(|e| e.id == id) {
                            r.entries.push(Entry { deleted_at: None, ..e.clone() });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    r
}

/// The groups as the window shows them: rows with the waiting writes on top.
/// `me` is the signed-in user's id when the rows do not show it yet (no groups at all).
pub fn view(rows: &Rows, queue: &[Mutation], trash: &[Entry], me: Option<&str>) -> Vec<Group> {
    let me = rows.me().or(me.map(String::from));
    let r = apply(rows, queue, me.as_deref(), trash);
    r.groups
        .iter()
        .map(|g| {
            let mut people: Vec<Person> = r.people.iter().filter(|p| p.group_id == g.id).cloned().collect();
            people.sort_by_key(|p| p.position);
            let mut entries: Vec<Entry> = r.entries.iter().filter(|e| e.group_id == g.id && e.deleted_at.is_none()).cloned().collect();
            sort_entries(&mut entries);
            let activity = r.activity.iter().filter(|a| a.group_id == g.id).cloned().collect();
            Group { id: g.id.clone(), name: g.name.clone(), currency: g.currency.clone(), people, entries, activity }
        })
        .collect()
}

/// Newest day first, like the web app. Within a day the newest entry first; a new one made here
/// has no createdAt yet and goes on top.
pub fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        b.day.cmp(&a.day).then_with(|| match (a.created_at.is_empty(), b.created_at.is_empty()) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => b.created_at.cmp(&a.created_at),
        })
    });
}

/// The write that makes a group with these people. `people` are (name, member user id).
pub fn group_create(id: &str, name: &str, currency: &str, people: &[(String, Option<String>)]) -> Mutation {
    let people: Vec<Value> = people
        .iter()
        .map(|(n, u)| match u {
            Some(u) => json!({ "id": crate::ids::uuid(), "name": n, "userId": u }),
            None => json!({ "id": crate::ids::uuid(), "name": n }),
        })
        .collect();
    Mutation::new("group.create", json!({ "id": id, "name": name, "currency": currency, "people": people }))
}

impl Group {
    /// Net per person in group order: paid minus owed. Positive means the group owes them.
    pub fn balances(&self) -> Vec<(String, i64)> {
        let mut net: Vec<(String, i64)> = self.people.iter().map(|p| (p.id.clone(), 0)).collect();
        for e in &self.entries {
            for s in &e.shares {
                if let Some(row) = net.iter_mut().find(|r| r.0 == s.person_id) {
                    row.1 += s.paid - s.owed;
                }
            }
        }
        net
    }

    pub fn you(&self) -> Option<&Person> {
        self.people.iter().find(|p| p.is_you)
    }

    /// Your net in this group, or None when you are not a person in it.
    pub fn my_net(&self) -> Option<i64> {
        let me = self.you()?;
        self.balances().into_iter().find(|b| b.0 == me.id).map(|b| b.1)
    }

    pub fn spent(&self) -> i64 {
        self.entries.iter().filter(|e| e.kind == "expense").map(|e| e.amount).sum()
    }

    pub fn person(&self, id: &str) -> Option<&Person> {
        self.people.iter().find(|p| p.id == id)
    }

    /// The name in the middle of a sentence: "you" in lower case.
    pub fn name_in(&self, id: &str) -> String {
        match self.person(id) {
            Some(p) if p.is_you => "you".into(),
            _ => self.name_of(id),
        }
    }

    pub fn name_of(&self, id: &str) -> String {
        match self.person(id) {
            Some(p) if p.is_you => "You".into(),
            Some(p) => p.name.clone(),
            None => "Someone".into(),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn rows() -> Rows {
        Rows {
            groups: vec![GroupRow { id: "g".into(), name: "Flat".into(), currency: "EUR".into(), created_at: String::new() }],
            people: vec![
                Person { id: "m".into(), group_id: "g".into(), name: "Mari".into(), user_id: Some("u".into()), position: 0, is_you: true },
                Person { id: "j".into(), group_id: "g".into(), name: "Jaan".into(), user_id: None, position: 1, is_you: false },
            ],
            entries: vec![],
            activity: vec![],
        }
    }

    pub fn rent(id: &str, amount: i64) -> EntryInput {
        EntryInput {
            id: id.into(),
            group_id: "g".into(),
            base_revision: None,
            kind: "expense".into(),
            title: "Rent".into(),
            amount,
            day: "2026-12-01".into(),
            note: String::new(),
            payers: vec![Payer { person_id: "m".into(), paid: amount }],
            split: SplitInput {
                mode: "equal".into(),
                parts: vec![Part { person_id: "m".into(), value: 1.0 }, Part { person_id: "j".into(), value: 1.0 }],
            },
        }
    }

    #[test]
    fn waiting_writes_count_in_balances() {
        let queue = vec![Mutation::save(&rent("e1", 80001))];
        let v = view(&rows(), &queue, &[], None);
        assert_eq!(v[0].entries.len(), 1);
        assert_eq!(v[0].balances(), [("m".to_string(), 40000), ("j".to_string(), -40000)]);
        assert_eq!(v[0].my_net(), Some(40000));
    }

    #[test]
    fn one_waiting_save_per_entry() {
        let mut q = Vec::new();
        let mut first = rent("e1", 100);
        first.base_revision = Some(3);
        enqueue(&mut q, Mutation::save(&first));
        let mut second = rent("e1", 200);
        second.base_revision = Some(4);
        enqueue(&mut q, Mutation::save(&second));
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].input["amount"], 200);
        assert_eq!(q[0].input["baseRevision"], 3);
    }

    #[test]
    fn groups_made_offline_show_at_once() {
        let q = vec![group_create("g2", "Trip", "SEK", &[("Mari".into(), Some("u".into())), ("Anna".into(), None)])];
        let v = view(&rows(), &q, &[], None);
        let trip = v.iter().find(|g| g.id == "g2").unwrap();
        assert_eq!(trip.people.len(), 2);
        assert!(trip.people[0].is_you);
    }

    #[test]
    fn merges_pulls() {
        let mut r = rows();
        let mut e = rent("e1", 100).to_entry().unwrap();
        e.revision = Some(1);
        r.merge(Pull { cursor: "c".into(), entries: vec![e.clone()], ..Pull::default() });
        assert_eq!(r.entries.len(), 1);
        e.deleted_at = Some("2026-12-05T10:00:00Z".into());
        r.merge(Pull { cursor: "c".into(), entries: vec![e], ..Pull::default() });
        assert_eq!(view(&r, &[], &[], None)[0].entries.len(), 0, "a deleted entry is hidden");
        r.merge(Pull { cursor: "c".into(), removed: Removed { groups: vec!["g".into()], ..Removed::default() }, ..Pull::default() });
        assert!(r.groups.is_empty() && r.people.is_empty() && r.entries.is_empty());
        r.merge(Pull { cursor: "c".into(), full: true, groups: rows().groups, ..Pull::default() });
        assert_eq!(r.groups.len(), 1);
    }

    #[test]
    fn undo_shows_the_entry_again() {
        let gone = rent("e1", 100).to_entry().unwrap();
        let q = vec![Mutation::new("entry.restore", json!({ "entryId": "e1" }))];
        assert_eq!(view(&rows(), &q, &[gone], None)[0].entries.len(), 1);
    }

    #[test]
    fn reads_the_server_json() {
        let json = r#"{"cursor":"w.1","full":true,"groups":[{"id":"g","name":"Trip","currency":"EUR","createdAt":"x","updatedAt":"y"}],
          "people":[{"id":"p","groupId":"g","name":"Mari","userId":"u","position":0,"isYou":true}],
          "entries":[{"id":"e","groupId":"g","kind":"expense","title":"Dinner","amount":11840,"day":"2026-12-03","splitMode":"equal",
            "note":"","revision":2,"createdAt":"x","updatedAt":"y","deletedAt":null,"shares":[{"personId":"p","paid":11840,"owed":11840,"weight":1}]}],
          "activity":[],"removed":{"groups":[],"people":[],"entries":[]}}"#;
        let p: Pull = serde_json::from_str(json).unwrap();
        let mut r = Rows::default();
        r.merge(p);
        assert_eq!(r.me().as_deref(), Some("u"));
        assert_eq!(view(&r, &[], &[], None)[0].spent(), 11840);
    }
}
