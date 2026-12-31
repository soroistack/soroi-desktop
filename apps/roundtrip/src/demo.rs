//! A made-up café API that really runs, on a free port of this computer. Every call in the demo works.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::model::Patch;
use crate::store::Store;

pub const ID: &str = "kohvik";
const TOKEN: &str = "kv_8f2c1a";

/// Starts the server and writes its project into a folder of its own in the temp folder.
pub fn start() -> Result<Store, String> {
    let port = serve().map_err(|e| format!("Cannot start the demo server: {e}"))?;
    let store = Store { root: std::env::temp_dir().join(format!("roundtrip-demo-{port}")) };
    let text = include_str!("demo.json").replace("PORT", &port.to_string());
    let patch: Patch = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut api = crate::model::Api::default();
    api.merge(patch).map_err(|bad| bad.join(", "))?;
    store.save_api(ID, &api)?;
    Ok(store)
}

struct Cafe {
    menu: Vec<Value>,
    orders: Vec<Value>,
}

fn serve() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let item = |id: u64, name: &str, kind: &str, price: u64, left: u64| json!({ "id": id, "name": name, "kind": kind, "price": price, "left": left });
    let menu = vec![
        item(1, "Espresso", "coffee", 260, 40),
        item(2, "Filter coffee", "coffee", 290, 25),
        item(3, "Flat white", "coffee", 380, 300),
        item(4, "Sencha", "tea", 340, 6),
        item(5, "Cinnamon bun", "food", 290, 200),
        item(6, "Kringle", "food", 320, 0),
    ];
    let cafe = Arc::new(Mutex::new(Cafe { menu, orders: Vec::new() }));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let cafe = cafe.clone();
            std::thread::spawn(move || {
                let _ = handle(stream, &cafe);
            });
        }
    });
    Ok(port)
}

fn handle(mut stream: TcpStream, cafe: &Mutex<Cafe>) -> std::io::Result<()> {
    let mut r = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    r.read_line(&mut first)?;
    let (mut length, mut token) = (0, false);
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let Some((k, v)) = line.split_once(':') else { continue };
        match k.to_lowercase().as_str() {
            "content-length" => length = v.trim().parse().unwrap_or(0),
            "authorization" => token = v.trim() == format!("Bearer {TOKEN}"),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body)?;
    let mut words = first.split_whitespace();
    let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or("/"));
    let body = serde_json::from_slice(&body).unwrap_or_default();
    // A real server takes a moment too.
    if !cfg!(test) {
        std::thread::sleep(std::time::Duration::from_millis(60 + 40 * (target.len() as u64 % 5)));
    }
    let (status, answer) = match cafe.lock() {
        Ok(mut c) => c.answer(method, target, token, &body),
        Err(_) => (500, json!({ "error": "The café is closed" })),
    };
    let text = if status == 204 { String::new() } else { answer.to_string() };
    write!(
        stream,
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Request-Id: req_{:06}\r\nConnection: close\r\n\r\n{text}",
        crate::format::reason(status),
        text.len(),
        crate::values::random().as_u64().unwrap_or(0) % 1_000_000
    )
}

fn error(status: u16, text: &str) -> (u16, Value) {
    (status, json!({ "error": text }))
}

impl Cafe {
    fn answer(&mut self, method: &str, target: &str, token: bool, body: &Value) -> (u16, Value) {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let q = |name: &str| query.split('&').filter_map(|p| p.split_once('=')).find(|p| p.0 == name).map(|p| p.1);
        let parts: Vec<&str> = path.split('/').skip(1).collect();
        let id: Option<u64> = parts.get(1).and_then(|p| p.parse().ok());
        let public = matches!((method, parts[0]), ("POST", "login") | ("GET", "menu"));
        if !public && !token {
            return error(401, "Log in first");
        }
        let person = json!({ "id": 1, "name": "Mari", "email": "mari@kohvik.example" });
        match (method, &parts[..]) {
            ("POST", ["login"]) => match (body["email"].as_str(), body["password"].as_str()) {
                (Some("mari@kohvik.example"), Some("flat-white")) => (200, json!({ "token": TOKEN, "user": person })),
                (Some(_), Some(_)) => error(401, "Wrong e-mail or password"),
                (None, _) => error(422, "email is required"),
                _ => error(422, "password is required"),
            },
            ("GET", ["me"]) => (200, person),
            ("GET", ["menu"]) => {
                if q("kind").is_some_and(|k| !["coffee", "tea", "food"].contains(&k)) {
                    return error(422, "kind must be coffee, tea or food");
                }
                let fits = |p: &&Value| {
                    q("kind").is_none_or(|k| p["kind"] == k) && (q("available") != Some("true") || p["left"] != 0)
                };
                (200, self.menu.iter().filter(fits).cloned().collect())
            }
            ("GET", ["menu", _]) => match self.menu.iter().find(|p| p["id"].as_u64() == id) {
                Some(p) => (200, p.clone()),
                None => error(404, "There is no such product"),
            },
            ("PATCH", ["menu", _]) => match self.menu.iter_mut().find(|p| p["id"].as_u64() == id) {
                Some(p) if body["left"].as_u64().is_some_and(|n| n <= 500) => {
                    p["left"] = body["left"].clone();
                    (200, p.clone())
                }
                Some(_) => error(422, "left must be a number from 0 to 500"),
                None => error(404, "There is no such product"),
            },
            ("GET", ["orders"]) => {
                let fits = |o: &&Value| q("status").is_none_or(|s| o["status"] == s);
                (200, self.orders.iter().rev().filter(fits).cloned().collect())
            }
            ("POST", ["orders"]) => self.order(body),
            (_, ["orders", _, rest @ ..]) => {
                let Some(at) = self.orders.iter().position(|o| o["id"].as_u64() == id) else {
                    return error(404, "There is no such order");
                };
                let o = &mut self.orders[at];
                match (method, rest) {
                    ("POST" | "DELETE", _) if o["status"] != "waiting" => {
                        error(409, &format!("The order is {} already", o["status"].as_str().unwrap_or("")))
                    }
                    ("POST", ["pay"]) if body["card"] == "tok_declined" => error(402, "The bank declined the card"),
                    ("POST", ["pay"]) if body["card"].is_string() => {
                        o["status"] = "paid".into();
                        (200, o.clone())
                    }
                    ("POST", ["pay"]) => error(422, "card is required"),
                    ("DELETE", []) => {
                        o["status"] = "cancelled".into();
                        (204, Value::Null)
                    }
                    _ => error(404, "There is nothing here"),
                }
            }
            _ => error(404, "There is nothing here"),
        }
    }

    fn order(&mut self, body: &Value) -> (u16, Value) {
        let items = body["items"].as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            return error(422, "items must have one item or more");
        }
        let mut total = 0;
        for i in &items {
            let count = i["count"].as_u64().unwrap_or(0);
            let Some(p) = self.menu.iter().find(|p| p["id"] == i["productId"]) else {
                return error(422, &format!("There is no product {}", i["productId"]));
            };
            if p["left"].as_u64() < Some(count) {
                let left = &p["left"];
                return error(409, &format!("Only {left} of {} left", p["name"].as_str().unwrap_or("")));
            }
            total += count * p["price"].as_u64().unwrap_or(0);
        }
        let id = 118 + self.orders.len();
        let o = json!({ "id": id, "status": "waiting", "total": total, "table": body["table"], "items": items });
        self.orders.push(o.clone());
        (201, o)
    }
}
