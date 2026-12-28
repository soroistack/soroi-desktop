//! The engine against the café of the demo, which is a real HTTP server.

use std::sync::atomic::AtomicBool;

use serde_json::json;

use crate::demo;
use crate::model::Patch;
use crate::run::{self, Input, Problem, Session};
use crate::store::{Call, Store};

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("roundtrip-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn every_flow_and_case_of_the_demo_does_what_it_says() {
    let store = demo::start().unwrap();
    let api = store.api(demo::ID).unwrap();
    let base = &api.servers[0].url;
    for f in &api.flows {
        let mut session = Session::default();
        let mut last = String::new();
        let ok = run::flow(&api, f, base, &mut session, &AtomicBool::new(false), |i, r| {
            last = format!("{} {r:?}", f.steps[i].call);
        });
        assert!(ok, "{}: {last}", f.name);
        assert!(session.values.contains_key("orderId"), "{}", f.name);
    }
    for e in &api.endpoints {
        for c in &e.cases {
            // Every case starts signed in and with a new order that waits for its payment.
            let mut s = Session::default();
            for k in ["POST /login", "POST /orders"] {
                let x = api.endpoint(k).unwrap();
                run::call(&api, x, &Input::of(x), base, &Default::default(), &mut s).unwrap();
            }
            let d = run::call(&api, e, &Input::case(e, c), base, &Default::default(), &mut s).unwrap();
            assert_eq!(d.answer.status, c.expect, "{} {}", e.key(), c.name);
        }
    }
    std::fs::remove_dir_all(store.root).unwrap();
}

#[test]
fn a_call_signs_in_by_itself() {
    let store = demo::start().unwrap();
    let mut api = store.api(demo::ID).unwrap();
    let base = api.servers[0].url.clone();
    let e = api.endpoint("GET /orders").unwrap().clone();
    let mut s = Session { sign_in: true, ..Session::default() };
    let d = run::call(&api, &e, &Input::of(&e), &base, &Default::default(), &mut s).unwrap();
    assert_eq!(d.answer.status, 200);
    let login = api.endpoints.iter_mut().find(|e| e.key() == "POST /login").unwrap();
    login.body.as_mut().unwrap().example = Some(json!({"email": "nobody@example.com", "password": "x"}));
    let mut s = Session { sign_in: true, ..Session::default() };
    let r = run::call(&api, &e, &Input::of(&e), &base, &Default::default(), &mut s);
    assert!(matches!(&r, Err(Problem::Send(t)) if t.contains("answered 401")), "{r:?}");
    std::fs::remove_dir_all(store.root).unwrap();
}

#[test]
fn secrets_stay_out_of_the_kept_calls() {
    let store = demo::start().unwrap();
    let mut api = store.api(demo::ID).unwrap();
    api.servers[0].name = "X".into();
    let e = api.endpoint("POST /login").unwrap();
    let mut s = Session::default();
    let r = run::call(&api, e, &Input::of(e), &api.servers[0].url, &Default::default(), &mut s);
    let token = s.values["token"].as_str().unwrap().to_string();
    let id = "kept";
    store.add_call(id, &api, &s.values, Call::new("POST /login", "X", "", Some(200), &r)).unwrap();
    let text = std::fs::read_to_string(store.path(id, "calls.json")).unwrap();
    assert!(!text.contains(&token) && text.contains("{{token}}"), "{text}");
    std::fs::remove_dir_all(store.root).unwrap();
}

#[test]
fn a_dead_server_gives_a_sentence() {
    let api = crate::model::Api::default();
    let e = serde_json::from_value(json!({"method": "GET", "path": "/"})).unwrap();
    let r = run::call(&api, &e, &Input::default(), "http://127.0.0.1:9", &Default::default(), &mut Session::default());
    let Err(Problem::Send(text)) = r else { panic!("{r:?}") };
    assert!(text.starts_with("Nothing answers at 127.0.0.1:9."), "{text}");
}

/// A worktree describes its own version. The main checkout still has the old one, and that is no news.
#[test]
fn changed_files_show_until_somebody_looked_at_them() {
    let dir = temp("drift");
    let (main, tree) = (dir.join("main"), dir.join("tree"));
    for d in [&main, &tree] {
        std::fs::create_dir_all(d.join("routes")).unwrap();
        std::fs::write(d.join("routes/a.ts"), "one").unwrap();
    }
    let store = Store { root: dir.join("store") };
    let patch = |v| serde_json::from_value::<Patch>(v).unwrap();
    let first = patch(json!({"name": "A", "watch": ["routes"],
        "endpoints": [{"method": "GET", "path": "/a", "source": "routes/a.ts:1"}]}));
    let api = store.merge("a", first, &main, &main).unwrap();
    assert!(crate::drift::changed(&api, &main).is_empty());

    std::fs::write(tree.join("routes/a.ts"), "two").unwrap();
    std::fs::write(tree.join("routes/b.ts"), "new").unwrap();
    assert_eq!(crate::drift::changed(&api, &tree), ["routes/a.ts", "routes/b.ts"]);
    let api = store.merge("a", patch(json!({"seen": ["routes/a.ts", "routes/b.ts"]})), &tree, &main).unwrap();
    assert!(crate::drift::changed(&api, &tree).is_empty());
    assert!(crate::drift::changed(&api, &main).is_empty());

    std::fs::write(main.join("routes/a.ts"), "three").unwrap();
    assert_eq!(crate::drift::changed(&api, &main), ["routes/a.ts"]);
    assert!(store.merge("a", patch(json!({"remove": ["GET /nope"]})), &main, &main).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
