//! Channels, messages and people as the Soroi Chat server sends them.

use std::io::Read;

use serde_json::Value;

pub const PERSONAL: &str = "00000000-0000-0000-0000-000000000000";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Space {
    pub id: String,
    pub name: String,
    pub unread: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Last {
    pub author: String,
    pub body: String,
    pub file: String,
    pub at: i64,
}

/// A channel or a direct message in the sidebar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    pub id: String,
    pub direct: bool,
    pub name: String,
    pub unread: bool,
    pub notices: u32,
    /// The other side of a direct message. A note to yourself has only you.
    pub people: Vec<String>,
    pub last: Option<Last>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoomInfo {
    pub id: String,
    pub direct: bool,
    pub name: String,
    pub topic: String,
    pub archived: bool,
    pub joined: bool,
    pub last_read: i64,
    pub people: Vec<String>,
    pub blocked: Option<String>,
}

/// A row of "All channels".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub topic: String,
    pub archived: bool,
    pub is_default: bool,
    pub joined: bool,
    pub members: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl Attachment {
    pub fn is_image(&self) -> bool {
        matches!(self.kind.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reaction {
    /// A character like "👍", or a workspace emoji as ":name:".
    pub emoji: String,
    pub users: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quote {
    pub id: String,
    pub author: String,
    pub body: String,
    pub file: String,
    pub deleted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub id: String,
    pub seq: i64,
    pub room: String,
    pub parent: Option<String>,
    pub quote: Option<Quote>,
    pub author: String,
    pub body: String,
    /// Milliseconds since 1970.
    pub at: i64,
    pub edited: bool,
    pub deleted: bool,
    pub replies: u32,
    pub last_reply_seq: i64,
    pub last_reply_at: i64,
    /// The MCP client that wrote it for the person.
    pub via: Option<String>,
    /// The name of an incoming webhook.
    pub bot: Option<String>,
    pub reactions: Vec<Reaction>,
    pub files: Vec<Attachment>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub email: String,
    pub color: String,
    pub admin: bool,
}

impl Member {
    pub fn shown(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { &self.email } else { name }
    }

    /// What people type after "@".
    pub fn label(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() {
            self.email.split('@').next().unwrap_or("")
        } else {
            name
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomEmoji {
    pub id: String,
    pub name: String,
}

/// A message in Activity: a mention, a direct message or a reply in one of your threads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    pub message: Message,
    pub mentioned: bool,
    pub direct: bool,
    pub room_name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub id: String,
    pub group: Option<String>,
    pub from: String,
    pub email: String,
    pub color: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asks {
    pub received: Vec<Ask>,
    pub sent: Vec<(String, String)>,
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn some(v: &Value, k: &str) -> Option<String> {
    v[k].as_str().filter(|x| !x.is_empty()).map(str::to_string)
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array()
        .map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
}

fn time(v: &Value, k: &str) -> i64 {
    v[k].as_str()
        .and_then(|x| chrono::DateTime::parse_from_rfc3339(x).ok())
        .map_or(0, |d| d.timestamp_millis())
}

pub fn list<T>(v: &Value, of: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array().map_or(Vec::new(), |a| a.iter().map(of).collect())
}

impl Space {
    pub fn of(v: &Value) -> Space {
        Space {
            id: s(v, "id"),
            name: s(v, "name"),
            unread: v["unread"].as_u64().unwrap_or(0) as u32,
        }
    }

    pub fn personal(&self) -> bool {
        self.id == PERSONAL
    }
}

impl Last {
    fn of(v: &Value) -> Last {
        Last {
            author: s(v, "authorId"),
            body: s(v, "body"),
            file: s(v, "fileName"),
            at: time(v, "createdAt"),
        }
    }
}

impl Quote {
    pub fn of(v: &Value) -> Quote {
        Quote {
            id: s(v, "id"),
            author: s(v, "authorId"),
            body: s(v, "body"),
            file: s(v, "fileName"),
            deleted: v["deleted"] == true,
        }
    }

    pub fn to(m: &Message) -> Quote {
        Quote {
            id: m.id.clone(),
            author: m.author.clone(),
            body: m.body.clone(),
            file: m.files.first().map_or(String::new(), |f| f.name.clone()),
            deleted: false,
        }
    }
}

impl Asks {
    pub fn of(v: &Value) -> Asks {
        let person = |v: &Value| {
            let from = Member::of(&v["from"]);
            (from.shown().to_string(), from.color)
        };
        let mut received = list(&v["received"], |v| {
            let (from, color) = person(v);
            Ask {
                id: s(v, "id"),
                group: None,
                from,
                email: s(v, "email"),
                color,
            }
        });
        received.extend(list(&v["invites"], |v| {
            let (from, color) = person(v);
            Ask {
                id: s(v, "channelId"),
                group: Some(s(v, "name")),
                from,
                email: String::new(),
                color,
            }
        }));
        Asks {
            received,
            sent: list(&v["sent"], |v| (s(v, "id"), s(v, "email"))),
        }
    }
}

impl Room {
    pub fn of(v: &Value) -> Room {
        Room {
            id: s(v, "id"),
            direct: v["kind"] != "channel",
            name: s(v, "name"),
            unread: v["unread"] == true,
            notices: v["notices"].as_u64().unwrap_or(0) as u32,
            people: ids(&v["people"]),
            last: v["last"].is_object().then(|| Last::of(&v["last"])),
        }
    }
}

impl RoomInfo {
    pub fn of(v: &Value) -> RoomInfo {
        RoomInfo {
            id: s(v, "id"),
            direct: v["kind"] != "channel",
            name: s(v, "name"),
            topic: s(v, "topic"),
            archived: v["archivedAt"].is_string(),
            joined: v["joined"] == true,
            last_read: v["lastReadSeq"].as_i64().unwrap_or(0),
            people: ids(&v["people"]),
            blocked: some(v, "blocked"),
        }
    }
}

impl Listed {
    pub fn of(v: &Value) -> Listed {
        Listed {
            id: s(v, "id"),
            name: s(v, "name"),
            topic: s(v, "topic"),
            archived: v["archivedAt"].is_string(),
            is_default: v["isDefault"] == true,
            joined: v["joined"] == true,
            members: v["memberCount"].as_u64().unwrap_or(0) as u32,
        }
    }
}

impl Attachment {
    pub fn of(v: &Value) -> Attachment {
        Attachment {
            id: s(v, "id"),
            name: s(v, "name"),
            kind: s(v, "type"),
            size: v["size"].as_u64().unwrap_or(0),
            width: v["width"].as_u64().map(|x| x as u32),
            height: v["height"].as_u64().map(|x| x as u32),
        }
    }
}

impl Reaction {
    pub fn of(v: &Value) -> Reaction {
        Reaction {
            emoji: s(v, "emoji"),
            users: ids(&v["userIds"]),
        }
    }
}

impl Message {
    pub fn of(v: &Value) -> Message {
        Message {
            id: s(v, "id"),
            seq: v["seq"].as_i64().unwrap_or(0),
            room: s(v, "channelId"),
            parent: some(v, "parentId"),
            quote: v["replyTo"].is_object().then(|| Quote::of(&v["replyTo"])),
            author: s(v, "authorId"),
            body: s(v, "body"),
            at: time(v, "createdAt"),
            edited: v["editedAt"].is_string(),
            deleted: v["deleted"] == true,
            replies: v["replyCount"].as_u64().unwrap_or(0) as u32,
            last_reply_seq: v["lastReplySeq"].as_i64().unwrap_or(0),
            last_reply_at: time(v, "lastReplyAt"),
            via: some(v, "via"),
            bot: some(v, "botName"),
            reactions: list(&v["reactions"], Reaction::of),
            files: list(&v["attachments"], Attachment::of),
        }
    }
}

impl Member {
    pub fn of(v: &Value) -> Member {
        Member {
            id: s(v, "userId"),
            name: s(v, "name"),
            email: s(v, "email"),
            color: s(v, "color"),
            admin: matches!(v["role"].as_str(), Some("owner" | "admin")),
        }
    }
}

impl CustomEmoji {
    pub fn of(v: &Value) -> CustomEmoji {
        CustomEmoji {
            id: s(v, "id"),
            name: s(v, "name"),
        }
    }
}

impl Notice {
    pub fn of(v: &Value) -> Notice {
        Notice {
            message: Message::of(v),
            mentioned: v["mentioned"] == true,
            direct: v["channelKind"] != "channel",
            room_name: s(v, "channelName"),
        }
    }
}

impl Message {
    pub fn file_names(&self) -> String {
        self.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

/// The list after a person adds or takes back one emoji, like reaction-list.ts on the server.
pub fn react(list: &mut Vec<Reaction>, user: &str, emoji: &str, on: bool) {
    match list.iter_mut().find(|r| r.emoji == emoji) {
        Some(r) if on && !r.users.iter().any(|u| u == user) => r.users.push(user.to_string()),
        Some(r) if !on => r.users.retain(|u| u != user),
        None if on => list.push(Reaction {
            emoji: emoji.to_string(),
            users: vec![user.to_string()],
        }),
        _ => {}
    }
    list.retain(|r| !r.users.is_empty());
}

/// Puts a page of messages into the list. The page is right for every message from its first one up to
/// `before`, so messages in that range that are not in the page are gone.
pub fn merge(list: &mut Vec<Message>, page: Vec<Message>, before: Option<i64>, reaches_start: bool) {
    let Some(first) = page.first().map(|m| m.seq) else {
        if before.is_none() {
            list.clear();
        }
        return;
    };
    // Newer messages than one page came while the app was away. What lies between is not loaded.
    let gap = before.is_none() && !reaches_start && list.last().is_some_and(|m| m.seq < first);
    if gap {
        list.clear();
    }
    let from = if reaches_start { i64::MIN } else { first };
    list.retain(|m| m.seq < from || before.is_some_and(|b| m.seq >= b));
    list.extend(page);
    list.sort_by_key(|m| m.seq);
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn random_u64() -> u64 {
    let mut buf = [0u8; 8];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .expect("/dev/urandom");
    u64::from_le_bytes(buf)
}

/// A random UUID v4. The server stores a resent id once, so a retry never sends a message twice.
pub fn new_id() -> String {
    let (a, b) = (random_u64(), random_u64());
    let hi = (a & 0xffff_ffff_ffff_0fff) | 0x4000;
    let lo = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        hi >> 32,
        (hi >> 16) & 0xffff,
        hi & 0xffff,
        lo >> 48,
        lo & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(seq: i64) -> Message {
        Message {
            id: seq.to_string(),
            seq,
            ..Default::default()
        }
    }

    fn seqs(list: &[Message]) -> Vec<i64> {
        list.iter().map(|m| m.seq).collect()
    }

    #[test]
    fn pages_merge_without_gaps_or_ghosts() {
        let mut list = vec![m(1), m(2), m(5), m(6)];
        // 6 was deleted, 7 is new.
        merge(&mut list, vec![m(5), m(7)], None, false);
        assert_eq!(seqs(&list), [1, 2, 5, 7]);
        merge(&mut list, vec![m(2)], Some(5), true);
        assert_eq!(seqs(&list), [2, 5, 7]);
        // The new page does not touch what is loaded, so the older part goes.
        merge(&mut list, vec![m(90), m(91)], None, false);
        assert_eq!(seqs(&list), [90, 91]);
    }

    #[test]
    fn reactions_keep_their_order() {
        let mut list = Vec::new();
        react(&mut list, "a", "👍", true);
        react(&mut list, "b", "🎉", true);
        react(&mut list, "b", "👍", true);
        react(&mut list, "b", "👍", true);
        assert_eq!(list[0].users, ["a", "b"]);
        react(&mut list, "b", "🎉", false);
        assert_eq!(list.len(), 1);
    }
}
