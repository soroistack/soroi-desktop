//! The Soroi Chat web API: tRPC over HTTP with superjson bodies, plus files. Every request carries the
//! desktop API token (`ch_…`) as `Authorization: Bearer`, and `x-workspace-id` names the workspace.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::live::{self, Signal};
use crate::model::{Ask, Asks, Attachment, CustomEmoji, Listed, Member, Message, Notice, PERSONAL, Reaction, Room, RoomInfo, Space, list};

/// The server takes files up to 50 MB.
pub const MAX_FILE: u64 = 50 * 1024 * 1024;

const CALL: Duration = Duration::from_secs(30);
/// Time for one file of 50 MB on a slow connection.
const TRANSFER: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The token is wrong, expired or revoked. The app asks the person to connect again.
    Unauthorized,
    Network(String),
    Server(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Connect to Soroi again."),
            ApiError::Network(_) => write!(f, "No connection."),
            ApiError::Server(e) => write!(f, "{e}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

/// A page of messages and the seq to read older ones from.
pub type Page = (Vec<Message>, Option<i64>);

#[derive(Clone, Debug, Default)]
pub struct Outgoing {
    pub id: String,
    pub room: String,
    pub parent: Option<String>,
    pub quote: Option<String>,
    pub body: String,
    pub files: Vec<String>,
}

pub type Listener = Box<dyn Fn(Option<String>, Signal) -> bool + Send + Sync>;

pub trait Hub: Send + Sync {
    fn spaces(&self) -> Result<Vec<Space>>;
    fn chat(&self, space: &str) -> Arc<dyn Chat>;
    fn listen(&self, out: Listener);
}

/// The calls the app needs. The server and the demo answer them.
pub trait Chat: Send + Sync {
    fn rooms(&self) -> Result<Vec<Room>>;
    fn room(&self, id: &str) -> Result<RoomInfo>;
    fn all_rooms(&self) -> Result<Vec<Listed>>;
    fn members(&self) -> Result<Vec<Member>>;
    fn emojis(&self) -> Result<Vec<CustomEmoji>>;
    fn messages(&self, room: &str, before: Option<i64>) -> Result<Page>;
    fn thread(&self, root: &str) -> Result<(Message, Vec<Message>)>;
    /// The newest mentions, direct messages and thread replies for the person.
    fn activity(&self) -> Result<Vec<Notice>>;
    fn send(&self, out: &Outgoing) -> Result<Message>;
    fn edit(&self, id: &str, body: &str) -> Result<Message>;
    fn delete(&self, id: &str) -> Result<()>;
    fn react(&self, message: &str, emoji: &str, on: bool) -> Result<Vec<Reaction>>;
    fn mark_read(&self, room: &str, seq: i64) -> Result<()>;
    fn create_room(&self, name: &str, topic: &str) -> Result<String>;
    fn join(&self, room: &str) -> Result<()>;
    fn leave(&self, room: &str) -> Result<()>;
    fn open_direct(&self, user: &str) -> Result<String>;
    fn upload(&self, room: &str, name: &str, bytes: &[u8], size: Option<(u32, u32)>) -> Result<Attachment>;
    /// The bytes behind a path like `/api/files/<id>`.
    fn bytes(&self, path: &str) -> Result<Vec<u8>>;
    fn asks(&self) -> Result<Asks>;
    fn ask(&self, email: &str) -> Result<Option<String>>;
    fn withdraw(&self, id: &str) -> Result<()>;
    fn answer(&self, ask: &Ask, yes: bool) -> Result<Option<String>>;
}

#[derive(Clone)]
pub struct Api {
    pub base: String,
    token: String,
    space: String,
    agent: Arc<Mutex<ureq::Agent>>,
    transfer: Duration,
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Reads a tRPC response: `{ result: { data: { json } } }` or `{ error: { json: { message, data: { code } } } }`.
fn trpc_result(status: u16, body: &str) -> Result<Value> {
    if status == 401 {
        return Err(ApiError::Unauthorized);
    }
    // The proxy answers these while the server restarts.
    if (502..=504).contains(&status) {
        return Err(ApiError::Network(format!("The server answered {status}.")));
    }
    let v: Value = serde_json::from_str(body).map_err(|_| ApiError::Server(format!("The server answered {status}.")))?;
    if let Some(err) = v.get("error") {
        let err = err.get("json").unwrap_or(err);
        if err["data"]["code"] == "UNAUTHORIZED" {
            return Err(ApiError::Unauthorized);
        }
        return Err(ApiError::Server(
            err["message"].as_str().unwrap_or("The request failed.").to_string(),
        ));
    }
    Ok(v["result"]["data"]["json"].clone())
}

fn network(e: ureq::Error) -> ApiError {
    ApiError::Network(e.to_string())
}

fn new_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

impl Api {
    pub fn new(base: &str, token: &str) -> Api {
        Api {
            base: base.trim_end_matches('/').to_string(),
            token: token.to_string(),
            space: String::new(),
            agent: Arc::new(Mutex::new(new_agent())),
            transfer: TRANSFER,
        }
    }

    fn url(&self, path: &str) -> String {
        let personal = if self.space == PERSONAL && path != "spaces.list" {
            "personal."
        } else {
            ""
        };
        format!("{}/api/trpc/{personal}{path}", self.base)
    }

    fn agent(&self) -> ureq::Agent {
        self.agent.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.token)
    }

    fn query(&self, path: &str, input: Option<Value>) -> Result<Value> {
        let mut url = self.url(path);
        if let Some(input) = input {
            url.push_str("?input=");
            url.push_str(&percent_encode(&json!({ "json": input }).to_string()));
        }
        let req = self
            .agent()
            .get(&url)
            .header("Authorization", self.auth())
            .header("x-workspace-id", &self.space);
        let mut resp = req.config().timeout_global(Some(CALL)).build().call().map_err(network)?;
        let status = resp.status().as_u16();
        trpc_result(status, &resp.body_mut().read_to_string().map_err(network)?)
    }

    fn mutate(&self, path: &str, input: Value) -> Result<Value> {
        let mut resp = self
            .agent()
            .post(self.url(path))
            .header("Authorization", self.auth())
            .header("x-workspace-id", &self.space)
            .header("Content-Type", "application/json")
            .config()
            .timeout_global(Some(CALL))
            .build()
            .send(json!({ "json": input }).to_string())
            .map_err(network)?;
        let status = resp.status().as_u16();
        trpc_result(status, &resp.body_mut().read_to_string().map_err(network)?)
    }

    /// Opens the stream of live events. It stays open until the server or the network ends it.
    pub fn events(&self) -> Result<impl std::io::Read + use<>> {
        let url = format!("{}/api/events", self.base);
        // Open connections can be dead after sleep or a network change, so the next calls get new ones.
        let agent = new_agent();
        *self.agent.lock().unwrap_or_else(|e| e.into_inner()) = agent.clone();
        let resp = agent
            .get(&url)
            .header("Authorization", self.auth())
            .header("Accept", "text/event-stream")
            .call()
            .map_err(network)?;
        match resp.status().as_u16() {
            200 => Ok(resp.into_body().into_reader()),
            401 => Err(ApiError::Unauthorized),
            s => Err(ApiError::Server(format!("The server answered {s}."))),
        }
    }
}

impl Hub for Api {
    fn spaces(&self) -> Result<Vec<Space>> {
        Ok(list(&self.query("spaces.list", None)?, Space::of))
    }

    fn chat(&self, space: &str) -> Arc<dyn Chat> {
        Arc::new(Api {
            space: space.to_string(),
            ..self.clone()
        })
    }

    fn listen(&self, out: Listener) {
        live::spawn(self.clone(), out);
    }
}

impl Chat for Api {
    fn rooms(&self) -> Result<Vec<Room>> {
        let v = self.query("channels.sidebar", None)?;
        let mut rooms = list(&v["channels"], Room::of);
        rooms.extend(list(&v["directs"], Room::of));
        Ok(rooms)
    }

    fn room(&self, id: &str) -> Result<RoomInfo> {
        Ok(RoomInfo::of(&self.query("channels.get", Some(json!({ "channelId": id })))?))
    }

    fn all_rooms(&self) -> Result<Vec<Listed>> {
        Ok(list(&self.query("channels.browse", None)?, Listed::of))
    }

    fn members(&self) -> Result<Vec<Member>> {
        Ok(list(&self.query("members.list", None)?, Member::of))
    }

    fn emojis(&self) -> Result<Vec<CustomEmoji>> {
        Ok(list(&self.query("emojis.list", None)?, CustomEmoji::of))
    }

    fn messages(&self, room: &str, before: Option<i64>) -> Result<Page> {
        let v = self.query("messages.list", Some(json!({ "channelId": room, "cursor": before })))?;
        Ok((list(&v["messages"], Message::of), v["olderCursor"].as_i64()))
    }

    fn thread(&self, root: &str) -> Result<(Message, Vec<Message>)> {
        let v = self.query("messages.thread", Some(json!({ "rootId": root })))?;
        Ok((Message::of(&v["root"]), list(&v["replies"], Message::of)))
    }

    fn activity(&self) -> Result<Vec<Notice>> {
        Ok(list(&self.query("messages.activity", Some(json!({})))?["items"], Notice::of))
    }

    fn send(&self, out: &Outgoing) -> Result<Message> {
        let input = json!({ "id": out.id, "channelId": out.room, "parentId": out.parent, "replyToId": out.quote, "body": out.body, "attachmentIds": out.files });
        Ok(Message::of(&self.mutate("messages.send", input)?))
    }

    fn edit(&self, id: &str, body: &str) -> Result<Message> {
        Ok(Message::of(&self.mutate("messages.edit", json!({ "id": id, "body": body }))?))
    }

    fn delete(&self, id: &str) -> Result<()> {
        self.mutate("messages.delete", json!({ "id": id })).map(|_| ())
    }

    fn react(&self, message: &str, emoji: &str, on: bool) -> Result<Vec<Reaction>> {
        Ok(list(
            &self.mutate("emojis.react", json!({ "messageId": message, "emoji": emoji, "on": on }))?,
            Reaction::of,
        ))
    }

    fn mark_read(&self, room: &str, seq: i64) -> Result<()> {
        self.mutate("channels.markRead", json!({ "channelId": room, "seq": seq }))
            .map(|_| ())
    }

    fn create_room(&self, name: &str, topic: &str) -> Result<String> {
        let v = self.mutate("channels.create", json!({ "name": name, "topic": topic }))?;
        Ok(v["id"].as_str().unwrap_or("").to_string())
    }

    fn join(&self, room: &str) -> Result<()> {
        self.mutate("channels.join", json!({ "channelId": room })).map(|_| ())
    }

    fn leave(&self, room: &str) -> Result<()> {
        self.mutate("channels.leave", json!({ "channelId": room })).map(|_| ())
    }

    fn open_direct(&self, user: &str) -> Result<String> {
        let v = self.mutate("channels.openDirect", json!({ "userId": user }))?;
        Ok(v["id"].as_str().unwrap_or("").to_string())
    }

    fn upload(&self, room: &str, name: &str, bytes: &[u8], size: Option<(u32, u32)>) -> Result<Attachment> {
        let mut req = self
            .agent()
            .post(format!("{}/api/files", self.base))
            .header("Authorization", self.auth())
            .header("Content-Type", crate::files::mime(name))
            .header("x-channel-id", room)
            .header("x-file-name", percent_encode(name));
        if let Some((w, h)) = size {
            req = req.header("x-width", w.to_string()).header("x-height", h.to_string());
        }
        let req = req.config().timeout_global(Some(self.transfer)).build();
        let mut resp = req.send(bytes).map_err(network)?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().map_err(network)?;
        if status == 401 {
            return Err(ApiError::Unauthorized);
        }
        let v: Value = serde_json::from_str(&text).map_err(|_| ApiError::Server(format!("The server answered {status}.")))?;
        if status != 200 {
            return Err(ApiError::Server(v["message"].as_str().unwrap_or("The upload failed.").to_string()));
        }
        Ok(Attachment::of(&v))
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>> {
        let mut resp = self
            .agent()
            .get(format!("{}{path}", self.base))
            .header("Authorization", self.auth())
            .config()
            .timeout_global(Some(self.transfer))
            .build()
            .call()
            .map_err(network)?;
        match resp.status().as_u16() {
            200 => resp.body_mut().with_config().limit(MAX_FILE + 1024).read_to_vec().map_err(network),
            401 => Err(ApiError::Unauthorized),
            404 => Err(ApiError::Server("The file is gone.".into())),
            s => Err(ApiError::Server(format!("The server answered {s}."))),
        }
    }

    fn asks(&self) -> Result<Asks> {
        Ok(Asks::of(&self.query("requests.list", None)?))
    }

    fn ask(&self, email: &str) -> Result<Option<String>> {
        let v = self.mutate("requests.send", json!({ "email": email }))?;
        Ok(v["channelId"].as_str().map(str::to_string))
    }

    fn withdraw(&self, id: &str) -> Result<()> {
        self.mutate("requests.withdraw", json!({ "id": id })).map(|_| ())
    }

    fn answer(&self, ask: &Ask, yes: bool) -> Result<Option<String>> {
        let answer = if yes { "accept" } else { "decline" };
        if ask.group.is_some() {
            self.mutate("groups.answer", json!({ "channelId": ask.id, "answer": answer }))?;
            return Ok(yes.then(|| ask.id.clone()));
        }
        let v = self.mutate("requests.answer", json!({ "id": ask.id, "answer": answer }))?;
        Ok(v["channelId"].as_str().map(str::to_string))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_trpc_answers() {
        assert_eq!(trpc_result(401, ""), Err(ApiError::Unauthorized));
        let err = r#"{"error":{"json":{"message":"No such channel.","data":{"code":"NOT_FOUND"}}}}"#;
        assert_eq!(trpc_result(404, err), Err(ApiError::Server("No such channel.".into())));
        assert_eq!(trpc_result(200, r#"{"result":{"data":{"json":{"ok":true}}}}"#).unwrap()["ok"], true);
    }

    /// A server where `answer` gets the number of the connection, the number of the request on it and
    /// the first line of the request. None keeps the connection open and silent.
    fn server(answer: impl Fn(usize, usize, &str) -> Option<String> + Send + Sync + 'static) -> Api {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let answer = std::sync::Arc::new(answer);
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let (mut stream, answer) = (stream.unwrap(), answer.clone());
                std::thread::spawn(move || {
                    let mut lines = BufReader::new(stream.try_clone().unwrap())
                        .lines()
                        .map_while(std::result::Result::ok);
                    let mut request = 0;
                    while let Some(first) = lines.next() {
                        lines.by_ref().find(|l| l.is_empty());
                        let Some(text) = answer(n, request, &first) else {
                            std::thread::sleep(Duration::from_secs(60));
                            return;
                        };
                        stream.write_all(text.as_bytes()).unwrap();
                        request += 1;
                    }
                });
            }
        });
        Api::new(&base, "ch_test")
    }

    fn json(status: &str, body: &str) -> Option<String> {
        Some(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}", body.len()))
    }

    /// The answer, or a failed test when it takes too long.
    fn soon<T: Send + 'static>(what: &str, run: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(run()));
        rx.recv_timeout(Duration::from_secs(4)).unwrap_or_else(|_| panic!("{what} hangs"))
    }

    #[test]
    fn a_new_live_connection_leaves_the_dead_ones_behind() {
        let empty = r#"{"result":{"data":{"json":[]}}}"#;
        let api = server(move |connection, request, first| match (connection, request) {
            // The computer slept, and nobody told this side that the connection is gone.
            (0, 1..) => None,
            _ if first.contains("/api/events") => Some("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n: hi\n".into()),
            _ => json("200 OK", empty),
        });
        api.members().unwrap();
        let a = api.clone();
        let _stream = soon("the live connection", move || a.events().unwrap());
        soon("the first load after it", move || api.members().unwrap());
    }

    #[test]
    fn a_download_that_stops_gives_up() {
        let mut api = server(|_, _, _| Some("HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc".into()));
        api.transfer = Duration::from_secs(1);
        assert!(soon("the download", move || api.bytes("/api/files/1").is_err()));
    }

    #[test]
    fn a_restarting_server_counts_as_no_connection() {
        let api = server(|_, _, _| json("502 Bad Gateway", "Bad Gateway"));
        assert!(matches!(api.send(&Outgoing::default()), Err(ApiError::Network(_))));
    }

    /// Runs against a local Chat server: SOROI_CHAT_TEST_URL and SOROI_CHAT_TEST_TOKEN.
    #[test]
    #[ignore = "needs a running Chat server"]
    fn live() {
        let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
        let hub = Api::new(&var("SOROI_CHAT_TEST_URL"), &var("SOROI_CHAT_TEST_TOKEN"));
        let (tx, rx) = std::sync::mpsc::channel();
        hub.listen(Box::new(move |_, s| s == Signal::Ping || tx.send(s).is_ok()));
        let spaces = hub.spaces().unwrap();
        let api = Api {
            space: spaces.iter().find(|s| !s.personal()).unwrap().id.clone(),
            ..hub.clone()
        };
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), Signal::Online);

        let rooms = api.rooms().unwrap();
        let general = rooms.iter().find(|r| r.name == "general").unwrap();
        assert!(!api.members().unwrap().is_empty());
        let out = Outgoing {
            id: crate::model::new_id(),
            room: general.id.clone(),
            body: "**Live** test".into(),
            ..Default::default()
        };
        let sent = api.send(&out).unwrap();
        assert_eq!(api.send(&out).unwrap().seq, sent.seq, "a resent id is stored once");
        let event = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(&event, Signal::Message { room, .. } if *room == general.id), "{event:?}");

        let on = api.react(&sent.id, "👍", true).unwrap();
        assert_eq!(on[0].emoji, "👍");
        assert!(api.edit(&sent.id, "Changed").unwrap().edited);
        let reply = Outgoing {
            id: crate::model::new_id(),
            parent: Some(sent.id.clone()),
            body: "A reply".into(),
            ..out.clone()
        };
        api.send(&reply).unwrap();
        assert_eq!(api.thread(&sent.id).unwrap().1.len(), 1);

        let png = include_bytes!("../assets/icons/soroi-chat-32.png");
        let file = api.upload(&general.id, "täpp 1.png", png, Some((32, 32))).unwrap();
        assert!(file.is_image());
        let with_file = Outgoing {
            id: crate::model::new_id(),
            body: String::new(),
            files: vec![file.id.clone()],
            ..out.clone()
        };
        assert_eq!(api.send(&with_file).unwrap().files[0].name, "täpp 1.png");
        assert_eq!(api.bytes(&format!("/api/files/{}", file.id)).unwrap(), png);
        assert!(!api.bytes("/emoji/noto-17/s/1f44d.webp").unwrap().is_empty());

        let (page, _) = api.messages(&general.id, None).unwrap();
        assert!(page.iter().any(|m| m.id == sent.id && m.replies == 1));
        api.mark_read(&general.id, page.last().unwrap().seq).unwrap();
        for m in [&with_file.id, &reply.id, &sent.id] {
            api.delete(m).unwrap();
        }
        api.activity().unwrap();
        api.all_rooms().unwrap();
    }
}
