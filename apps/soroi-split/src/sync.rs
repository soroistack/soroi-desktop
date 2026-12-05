//! Sync with the web app on a thread of its own. One round pushes the waiting writes in batches,
//! then pulls what changed. A network error stops the round and keeps the queue for later.
//! A refused write (a conflict, a deleted entry) is dropped and the person is told why.

use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use eframe::egui;

use crate::api::{ApiError, MAX_PUSH, Pushed, Remote};
use crate::model::{Mutation, Pull};

/// How often the app pulls while it is open. The web page polls every 10 seconds too.
pub const EVERY: Duration = Duration::from_secs(10);

pub enum Ask {
    Now { client_id: String, cursor: Option<String>, writes: Vec<Mutation> },
    Stop,
}

#[derive(Debug, Default)]
pub struct Outcome {
    /// Writes the server took, by id.
    pub done: Vec<String>,
    /// Writes the server refused, with its reason.
    pub refused: Vec<(Mutation, String)>,
    pub pull: Option<Pull>,
    pub error: Option<ApiError>,
}

pub fn spawn(remote: Box<dyn Remote>, rx: Receiver<Ask>, tx: Sender<Outcome>, ctx: egui::Context) {
    std::thread::spawn(move || {
        while let Ok(ask) = rx.recv() {
            match ask {
                Ask::Stop => break,
                Ask::Now { client_id, cursor, writes } => {
                    let out = round(remote.as_ref(), &client_id, cursor.as_deref(), &writes);
                    if tx.send(out).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            }
        }
    });
}

pub fn round(remote: &dyn Remote, client_id: &str, cursor: Option<&str>, writes: &[Mutation]) -> Outcome {
    let mut out = Outcome::default();
    for batch in writes.chunks(MAX_PUSH) {
        match remote.push(client_id, batch) {
            Ok(results) => {
                for (id, r) in results {
                    match r {
                        Pushed::Ok => out.done.push(id),
                        Pushed::Refused(why) => {
                            if let Some(m) = batch.iter().find(|m| m.id == id) {
                                out.refused.push((m.clone(), why));
                            }
                        }
                    }
                }
            }
            Err(ApiError::Refused(why)) => {
                // The whole batch did not pass the server's checks. Nothing in it will pass later.
                out.refused.extend(batch.iter().map(|m| (m.clone(), why.clone())));
            }
            Err(e) => {
                out.error = Some(e);
                return out;
            }
        }
    }
    match remote.pull(cursor) {
        Ok(p) => out.pull = Some(p),
        Err(e) => out.error = Some(e),
    }
    out
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;
    use crate::api::Result;
    use crate::model::tests::rent;

    #[derive(Default)]
    struct Fake {
        offline: bool,
        batches: RefCell<Vec<usize>>,
    }

    // The fake stays on one thread in tests.
    unsafe impl Send for Fake {}

    impl Remote for Fake {
        fn pull(&self, _cursor: Option<&str>) -> Result<Pull> {
            Ok(Pull { cursor: "c".into(), ..Pull::default() })
        }
        fn push(&self, _client: &str, writes: &[Mutation]) -> Result<Vec<(String, Pushed)>> {
            if self.offline {
                return Err(ApiError::Network("down".into()));
            }
            self.batches.borrow_mut().push(writes.len());
            Ok(writes
                .iter()
                .map(|m| {
                    let r = if m.input["amount"] == 999 { Pushed::Refused("Jaan changed this expense after you opened it.".into()) } else { Pushed::Ok };
                    (m.id.clone(), r)
                })
                .collect())
        }
    }

    #[test]
    fn pushes_in_batches_and_drops_refused_writes() {
        let fake = Fake::default();
        let mut writes: Vec<Mutation> = (0..150).map(|i| Mutation::save(&rent(&format!("e{i}"), 100))).collect();
        writes.push(Mutation::save(&rent("x", 999)));
        writes.push(Mutation::new("entry.delete", json!({ "entryId": "y" })));
        let out = round(&fake, "client", None, &writes);
        assert_eq!(*fake.batches.borrow(), [100, 52]);
        assert_eq!(out.done.len(), 151);
        assert_eq!(out.refused.len(), 1);
        assert_eq!(out.pull.unwrap().cursor, "c");
    }

    #[test]
    fn keeps_the_queue_offline() {
        let fake = Fake { offline: true, ..Fake::default() };
        let out = round(&fake, "client", None, &[Mutation::save(&rent("a", 100))]);
        assert!(out.done.is_empty() && out.refused.is_empty() && out.pull.is_none());
        assert!(matches!(out.error, Some(ApiError::Network(_))));
    }

    /// Runs against a Split dev server: SOROI_SPLIT_TEST_URL and SOROI_SPLIT_TEST_TOKEN.
    /// Adds an expense to the first group, sends it twice, makes a conflict from another device and deletes it.
    #[test]
    #[ignore]
    fn live_queue() {
        use crate::api::Api;
        use crate::model::{EntryInput, Part, Payer, Rows, SplitInput};
        let api = Api::new(&std::env::var("SOROI_SPLIT_TEST_URL").unwrap(), &std::env::var("SOROI_SPLIT_TEST_TOKEN").unwrap());
        let first = round(&api, "desktop-test-a", None, &[]).pull.unwrap();
        let mut rows = Rows::default();
        let cursor = first.cursor.clone();
        rows.merge(first);
        let g = rows.groups[0].clone();
        let people: Vec<_> = rows.people.iter().filter(|p| p.group_id == g.id).cloned().collect();
        let id = crate::ids::uuid();
        let mut input = EntryInput {
            id: id.clone(),
            group_id: g.id.clone(),
            base_revision: None,
            kind: "expense".into(),
            title: "Desktop live test".into(),
            amount: 1001,
            day: crate::days::today(0),
            note: String::new(),
            payers: vec![Payer { person_id: people[0].id.clone(), paid: 1001 }],
            split: SplitInput { mode: "equal".into(), parts: people.iter().map(|p| Part { person_id: p.id.clone(), value: 1.0 }).collect() },
        };
        let save = Mutation::save(&input);
        let out = round(&api, "desktop-test-a", Some(&cursor), std::slice::from_ref(&save));
        assert_eq!(out.done.len(), 1);
        // The same write again, as after a lost answer: saved once.
        let out = round(&api, "desktop-test-a", Some(&cursor), &[save]);
        assert_eq!(out.done.len(), 1);
        rows.merge(out.pull.unwrap());
        let saved = rows.entries.iter().filter(|e| e.id == id).collect::<Vec<_>>();
        assert_eq!(saved.len(), 1);
        let rev = saved[0].revision;

        // Another device edits it, then this one sends an edit made on the old revision.
        input.base_revision = rev;
        input.amount = 2002;
        input.payers[0].paid = 2002;
        assert_eq!(round(&api, "desktop-test-b", None, &[Mutation::save(&input)]).done.len(), 1);
        input.amount = 3003;
        input.payers[0].paid = 3003;
        let out = round(&api, "desktop-test-a", None, &[Mutation::save(&input)]);
        assert_eq!(out.refused.len(), 1, "an edit on an old revision from another device is refused");
        eprintln!("conflict message: {}", out.refused[0].1);

        let del = Mutation::new("entry.delete", json!({ "entryId": id }));
        assert_eq!(round(&api, "desktop-test-a", None, &[del]).done.len(), 1);
    }
}
