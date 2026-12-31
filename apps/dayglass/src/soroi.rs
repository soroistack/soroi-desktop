//! Soroi Calendar sync. After sign-in (see `signin.rs`) every calendar on the person's Soroi list
//! shows here as `soroi:<id>`. Dayglass downloads the stored events, keeps the last copy in the
//! cache folder and expands the repeats itself, like a feed. Changes go straight to the server.

use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};

use crate::account::Account;
use crate::ics::{Event, Stamp};
use crate::local::Form;
use crate::settings::{Calendar, Settings};

pub const PREFIX: &str = "soroi:";

/// Single events that ended longer ago than this are not downloaded.
const HISTORY_DAYS: i64 = 400;

pub fn is_soroi(url: &str) -> bool {
    url.starts_with(PREFIX)
}

/// A web feed the server can read for every device. Files and demo feeds stay on this computer.
pub fn is_web_feed(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

pub fn url_of(id: &str) -> String {
    format!("{PREFIX}{id}")
}

pub fn random_u64() -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .is_ok()
    {
        return u64::from_le_bytes(buf);
    }
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

pub fn new_id() -> String {
    let (a, b) = (random_u64(), random_u64());
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        0x8000 | ((b >> 48) & 0x3fff),
        b & 0xffff_ffff_ffff
    )
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The token is wrong, expired or revoked. The person signs in again.
    Unauthorized,
    Network(String),
    Server(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Connect to Soroi again"),
            ApiError::Network(e) => write!(f, "No connection: {e}"),
            ApiError::Server(e) => write!(f, "{e}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemoteCalendar {
    pub id: String,
    pub name: String,
    pub writable: bool,
    /// The person's own calendar, not one shared with them.
    pub owner: bool,
    pub active: bool,
    /// From an iCal link that the server reads. Its events are read-only. The link itself is
    /// only sent to the owner.
    pub feed: bool,
    pub feed_url: Option<String>,
    pub feed_error: Option<String>,
}

/// One stored event. A repeating event is one row; Dayglass expands it.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteEvent {
    pub id: String,
    pub calendar_id: String,
    pub birthday: bool,
    pub birth_year_known: bool,
    pub title: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub all_day: bool,
    pub repeat: String,
    pub repeat_until: Option<String>,
    pub location: String,
    pub notes: String,
}

/// A Soroi Notes page with a date, from every workspace of the person. `when` is the plan JSON of
/// Notes, the same as the desktop Notes app writes. `done` is None for a page that is not a task.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteTask {
    pub page_id: String,
    pub title: String,
    pub when: Value,
    pub done: Option<bool>,
    /// An open task past its day, as the web shows it on today. `when` keeps the real day.
    pub late: bool,
}

/// What the server sent: `{ calendars, events, tasks }` in the server's own JSON.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub calendars: Vec<RemoteCalendar>,
    pub events: Vec<RemoteEvent>,
    pub tasks: Vec<RemoteTask>,
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn time(v: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v.as_str()?)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

impl Snapshot {
    pub fn parse(v: &Value) -> Snapshot {
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        Snapshot {
            calendars: list("calendars")
                .iter()
                .filter(|c| c["listed"] != false)
                .map(|c| RemoteCalendar {
                    id: s(c, "id"),
                    name: s(c, "name"),
                    writable: matches!(c["role"].as_str(), Some("owner" | "edit"))
                        && c["feed"] != true,
                    owner: c["role"] == "owner",
                    active: c["active"] != false,
                    feed: c["feed"] == true,
                    feed_url: c["feedUrl"].as_str().map(str::to_string),
                    feed_error: c["feedError"].as_str().map(str::to_string),
                })
                .filter(|c| !c.id.is_empty())
                .collect(),
            events: list("events")
                .iter()
                .filter_map(|e| {
                    Some(RemoteEvent {
                        id: s(e, "id"),
                        calendar_id: s(e, "calendarId"),
                        birthday: e["kind"] == "birthday",
                        birth_year_known: e["birthYearKnown"] == true,
                        title: s(e, "title"),
                        starts_at: time(&e["startsAt"])?,
                        ends_at: time(&e["endsAt"])?,
                        all_day: e["allDay"] == true,
                        repeat: e["repeat"].as_str().unwrap_or("none").to_string(),
                        repeat_until: e["repeatUntil"].as_str().map(str::to_string),
                        location: s(e, "location"),
                        notes: s(e, "notes"),
                    })
                })
                .collect(),
            tasks: list("tasks")
                .iter()
                .map(|t| RemoteTask {
                    page_id: s(t, "pageId"),
                    title: s(t, "title"),
                    when: t["when"].clone(),
                    done: t["done"].as_bool(),
                    late: t["late"] == true,
                })
                .filter(|t| !t.page_id.is_empty())
                .collect(),
        }
    }

    pub fn task(&self, page_id: &str) -> Option<&RemoteTask> {
        self.tasks.iter().find(|t| t.page_id == page_id)
    }

    pub fn calendar(&self, url: &str) -> Option<&RemoteCalendar> {
        let id = url.strip_prefix(PREFIX)?;
        self.calendars.iter().find(|c| c.id == id)
    }

    pub fn event(&self, id: &str) -> Option<&RemoteEvent> {
        self.events.iter().find(|e| e.id == id)
    }

    /// The calendar that takes the place of the built-in one: the person's own "Personal", else
    /// their first own calendar. None when they own none, so nothing goes to a shared calendar.
    pub fn home(&self) -> Option<&RemoteCalendar> {
        let own = || self.calendars.iter().filter(|c| c.owner && c.writable);
        own()
            .find(|c| c.name == crate::local::NAME)
            .or_else(|| own().next())
    }

    /// The calendar as an iCalendar feed, so the rest of Dayglass reads it like any other.
    pub fn feed(&self, cal: &RemoteCalendar, zone: Tz) -> String {
        let events: Vec<Event> = self
            .events
            .iter()
            .filter(|e| e.calendar_id == cal.id)
            .map(|e| event_of(e, zone))
            .collect();
        crate::local::to_ics(&cal.name, &events)
    }
}

fn cache_path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("dayglass").join("soroi.json"))
}

/// Changes with every download, so the Notes calendar reads the tasks again.
pub fn cache_stamp() -> Option<std::time::SystemTime> {
    std::fs::metadata(cache_path()?).ok()?.modified().ok()
}

/// The page on the web. Notes runs next to Calendar, on the same domain.
pub fn notes_page_url(server: &str, page_id: &str) -> String {
    format!(
        "{}/p/{page_id}",
        server.replacen("://calendar.", "://notes.", 1)
    )
}

pub fn read_cache() -> Snapshot {
    cache_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .map(|v| Snapshot::parse(&v))
        .unwrap_or_default()
}

fn write_cache(v: &Value) {
    let Some(p) = cache_path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, v.to_string()).is_err() || std::fs::rename(&tmp, &p).is_err() {
        eprintln!("dayglass: cannot write cache {}", p.display());
    }
}

pub fn remove_cache() {
    if let Some(p) = cache_path() {
        let _ = std::fs::remove_file(p);
    }
}

/// One calendar's feed for the bar and `--sync`, which fetch link by link. One download serves
/// every Soroi calendar for a minute.
pub fn fetch_feed(url: &str) -> Result<String, String> {
    use std::sync::Mutex;
    use std::time::Instant;
    static LAST: Mutex<Option<(Instant, Snapshot)>> = Mutex::new(None);
    let account = Account::load().ok_or("Connect to Soroi in Calendars")?;
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = last
        .as_ref()
        .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(60));
    if !fresh {
        let snap = Api::new(&account).fetch().map_err(|e| e.to_string())?;
        *last = Some((Instant::now(), snap));
    }
    let snap = &last.as_ref().ok_or("No data")?.1;
    let cal = snap
        .calendar(url)
        .ok_or("This calendar is no longer on your Soroi list")?;
    let text = snap.feed(cal, crate::tz::local());
    crate::sync::write_cache(url, &text);
    Ok(text)
}

/// The repeat rule the web app uses. A monthly event on the 31st falls on the last day of a
/// shorter month, and a birthday on 29 February on the 28th, like date-fns `addMonths`.
fn rrule(repeat: &str, first: NaiveDate, until: Option<&str>) -> Option<String> {
    let mut rule = match repeat {
        "daily" => "FREQ=DAILY".to_string(),
        "weekly" => "FREQ=WEEKLY".to_string(),
        "monthly" if first.day() > 28 => {
            format!("FREQ=MONTHLY;BYMONTHDAY={},-1;BYSETPOS=1", first.day())
        }
        "monthly" => "FREQ=MONTHLY".to_string(),
        "yearly" if first.month() == 2 && first.day() == 29 => {
            "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29,-1;BYSETPOS=1".to_string()
        }
        "yearly" => "FREQ=YEARLY".to_string(),
        _ => return None,
    };
    // The last day counts whole, in the zone of the event, as on the web.
    if let Some(d) = until.and_then(|u| NaiveDate::parse_from_str(u, "%Y-%m-%d").ok()) {
        rule.push_str(&format!(";UNTIL={}", d.format("%Y%m%d")));
    }
    Some(rule)
}

/// Whole days are stored at UTC midnight. A timed series repeats on the wall-clock time of
/// this computer's zone, so it is written in that zone.
pub fn event_of(e: &RemoteEvent, zone: Tz) -> Event {
    let repeating = e.repeat != "none";
    let (start, end, first) = if e.all_day {
        let first = e.starts_at.date_naive();
        (
            Stamp::Date(first),
            Stamp::Date(e.ends_at.date_naive()),
            first,
        )
    } else if repeating {
        let wall = |t: &DateTime<Utc>| t.with_timezone(&zone).naive_local();
        let name = Some(zone.name().to_string());
        let first = wall(&e.starts_at);
        (
            Stamp::Zoned(first, name.clone()),
            Stamp::Zoned(wall(&e.ends_at), name),
            first.date(),
        )
    } else {
        (
            Stamp::Utc(e.starts_at.naive_utc()),
            Stamp::Utc(e.ends_at.naive_utc()),
            e.starts_at.date_naive(),
        )
    };
    Event {
        uid: e.id.clone(),
        summary: if e.birthday {
            format!("Birthday: {}", e.title)
        } else {
            e.title.clone()
        },
        location: e.location.clone(),
        description: e.notes.clone(),
        start: Some(start),
        end: Some(end),
        rrule: rrule(&e.repeat, first, e.repeat_until.as_deref()),
        ..Event::default()
    }
}

/// Puts the Soroi list into the settings: new calendars at the end, gone ones out, names from
/// the server. Returns the links of removed calendars. Colors and on/off stay this computer's.
pub fn reconcile(s: &mut Settings, remote: &[RemoteCalendar]) -> Vec<String> {
    let mut removed = Vec::new();
    s.calendars.retain(|c| {
        let keep = !is_soroi(&c.url) || remote.iter().any(|r| url_of(&r.id) == c.url);
        if !keep {
            removed.push(c.url.clone());
        }
        keep
    });
    for r in remote {
        let url = url_of(&r.id);
        match s.calendars.iter_mut().find(|c| c.url == url) {
            Some(c) => c.name = r.name.clone(),
            None => {
                let hue = s.free_hue();
                s.calendars.push(Calendar {
                    name: r.name.clone(),
                    url,
                    hue,
                    on: r.active,
                });
            }
        }
    }
    removed
}

#[derive(Clone)]
pub struct Api {
    base: String,
    token: String,
    agent: ureq::Agent,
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
fn trpc_result(status: u16, body: &str) -> Result<Value, ApiError> {
    if status == 401 {
        return Err(ApiError::Unauthorized);
    }
    let v: Value = serde_json::from_str(body)
        .map_err(|_| ApiError::Server(format!("The server answered {status}.")))?;
    if let Some(err) = v.get("error") {
        let err = err.get("json").unwrap_or(err);
        if err["data"]["code"] == "UNAUTHORIZED" {
            return Err(ApiError::Unauthorized);
        }
        return Err(ApiError::Server(
            err["message"]
                .as_str()
                .unwrap_or("The request failed.")
                .to_string(),
        ));
    }
    Ok(v["result"]["data"]["json"].clone())
}

/// A superjson body. `dates` names the fields that hold a `Date`.
fn superjson(input: Value, dates: &[&str]) -> Value {
    if dates.is_empty() {
        return json!({ "json": input });
    }
    let values: serde_json::Map<String, Value> = dates
        .iter()
        .map(|k| (k.to_string(), json!(["Date"])))
        .collect();
    json!({ "json": input, "meta": { "values": values } })
}

fn iso(t: &DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl Api {
    pub fn new(account: &Account) -> Api {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .user_agent(concat!("dayglass/", env!("CARGO_PKG_VERSION")))
            .http_status_as_error(false)
            .build();
        Api {
            base: account.server.trim_end_matches('/').to_string(),
            token: account.token.clone(),
            agent: ureq::Agent::new_with_config(config),
        }
    }

    fn query(&self, path: &str, input: Option<Value>) -> Result<Value, ApiError> {
        let mut url = format!("{}/api/trpc/{path}", self.base);
        if let Some(input) = input {
            url.push_str("?input=");
            url.push_str(&percent_encode(&input.to_string()));
        }
        let mut resp = self
            .agent
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .call()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }

    fn mutate(&self, path: &str, input: Value) -> Result<Value, ApiError> {
        let url = format!("{}/api/trpc/{path}", self.base);
        let mut resp = self
            .agent
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .send(input.to_string())
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }

    /// Downloads the list and the events, and keeps them in the cache.
    pub fn fetch(&self) -> Result<Snapshot, ApiError> {
        let cals = self.query("calendars.list", None)?;
        let since = Utc::now() - chrono::Duration::days(HISTORY_DAYS);
        let events = self.query(
            "events.all",
            Some(superjson(json!({ "since": iso(&since) }), &["since"])),
        )?;
        let zone = crate::tz::local();
        let since_day = since.with_timezone(&zone).date_naive();
        let today = Utc::now().with_timezone(&zone).date_naive();
        let input = json!({
            "since": since_day.to_string(), "today": today.to_string(), "timeZone": zone.name(),
        });
        let tasks = self.query("tasks.all", Some(superjson(input, &[])))?;
        let v = json!({ "calendars": cals["calendars"], "events": events, "tasks": tasks });
        write_cache(&v);
        Ok(Snapshot::parse(&v))
    }

    pub fn save(&self, d: &Draft) -> Result<(), ApiError> {
        let mut input = json!({
            "calendarId": d.calendar_id,
            "kind": if d.keep.birthday { "birthday" } else { "event" },
            "birthYearKnown": d.keep.birth_year_known,
            "title": d.title,
            "startsAt": iso(&d.starts_at),
            "endsAt": iso(&d.ends_at),
            "allDay": d.all_day,
            "repeat": d.keep.repeat,
            "repeatUntil": d.keep.repeat_until,
            "location": d.location,
            "notes": d.notes,
        });
        let path = match &d.id {
            Some(id) => {
                input["eventId"] = json!(id);
                "events.update"
            }
            None => {
                if let Some(id) = &d.new_id {
                    input["id"] = json!(id);
                }
                "events.create"
            }
        };
        self.mutate(path, superjson(input, &["startsAt", "endsAt"]))
            .map(|_| ())
    }

    /// Adds a calendar from an iCal link on the server. The server reads it once before it
    /// answers, so a wrong link fails here.
    pub fn subscribe(&self, url: &str, name: &str) -> Result<(), ApiError> {
        let mut input = json!({ "url": url, "color": "sky" });
        if !name.trim().is_empty() {
            input["name"] = json!(name.trim());
        }
        self.mutate("calendars.subscribe", superjson(input, &[]))
            .map(|_| ())
    }

    pub fn remove_calendar(&self, id: &str) -> Result<(), ApiError> {
        self.mutate(
            "calendars.remove",
            superjson(json!({ "calendarId": id }), &[]),
        )
        .map(|_| ())
    }

    /// Ticks a Notes task off or opens it again. The server keeps the date and the reminder.
    pub fn set_task_done(&self, t: &RemoteTask, done: bool) -> Result<(), ApiError> {
        let w = &t.when;
        let when = json!({
            "date": w["date"], "time": w["time"], "endDate": w["endDate"], "endTime": w["endTime"],
        });
        let input = json!({ "pageId": t.page_id, "when": when, "done": done });
        self.mutate("tasks.setPlan", superjson(input, &[]))
            .map(|_| ())
    }

    /// Makes a single event an open task in Soroi Notes, in the person's first workspace.
    pub fn event_to_task(&self, event_id: &str, zone: Tz) -> Result<(), ApiError> {
        let input = json!({ "eventId": event_id, "timeZone": zone.name() });
        self.mutate("tasks.fromEvent", superjson(input, &[]))
            .map(|_| ())
    }

    /// Makes a dated Notes page an event in the calendar. The page stays in Notes without its date.
    pub fn task_to_event(
        &self,
        page_id: &str,
        calendar_id: &str,
        zone: Tz,
    ) -> Result<(), ApiError> {
        let input =
            json!({ "pageId": page_id, "calendarId": calendar_id, "timeZone": zone.name() });
        self.mutate("tasks.toEvent", superjson(input, &[]))
            .map(|_| ())
    }

    pub fn delete(&self, id: &str) -> Result<(), ApiError> {
        match self.mutate("events.remove", superjson(json!({ "eventId": id }), &[])) {
            // Already gone on the server.
            Err(ApiError::Server(m)) if m.contains("not found") => Ok(()),
            r => r.map(|_| ()),
        }
    }
}

/// What an edit keeps from the stored event: the form has no fields for these.
#[derive(Clone, Debug, PartialEq)]
pub struct Keep {
    pub birthday: bool,
    pub birth_year_known: bool,
    pub repeat: String,
    pub repeat_until: Option<String>,
}

impl Default for Keep {
    fn default() -> Self {
        Keep {
            birthday: false,
            birth_year_known: false,
            repeat: "none".into(),
            repeat_until: None,
        }
    }
}

/// An event to create or change on the server.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub id: Option<String>,
    pub new_id: Option<String>,
    pub calendar_id: String,
    pub title: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub all_day: bool,
    pub location: String,
    pub notes: String,
    pub keep: Keep,
}

/// The form for a stored event. A series opens on its first day.
pub fn form_of(e: &RemoteEvent, zone: Tz) -> Form {
    let ev = event_of(e, zone);
    let mut f = Form::from_event(&ev);
    f.title = e.title.clone();
    f.cal = url_of(&e.calendar_id);
    f.keep = Some(Keep {
        birthday: e.birthday,
        birth_year_known: e.birth_year_known,
        repeat: e.repeat.clone(),
        repeat_until: e.repeat_until.clone(),
    });
    // Times show in this computer's zone, also for single events stored in UTC.
    if !e.all_day {
        let wall = |t: &DateTime<Utc>| t.with_timezone(&zone).naive_local();
        f.date = wall(&e.starts_at).format("%Y-%m-%d").to_string();
        f.start = wall(&e.starts_at).format("%H:%M").to_string();
        f.end = wall(&e.ends_at).format("%H:%M").to_string();
    }
    f
}

/// A built-in event as a new event in the Soroi calendar `calendar_id`.
pub fn draft_of_local(e: &Event, calendar_id: &str, zone: Tz) -> Result<Draft, String> {
    let mut f = Form::from_event(e);
    f.uid = None;
    f.cal = url_of(calendar_id);
    draft_of(&f, zone)
}

/// The form as a server event. Whole days go to UTC midnight, times to an instant in `zone`.
pub fn draft_of(f: &Form, zone: Tz) -> Result<Draft, String> {
    let calendar_id = f
        .cal
        .strip_prefix(PREFIX)
        .ok_or("Pick a Soroi calendar")?
        .to_string();
    let e = f.event(zone.name())?;
    let at = |s: &Option<Stamp>| -> DateTime<Utc> {
        match s {
            Some(Stamp::Date(d)) => Utc.from_utc_datetime(&d.and_time(NaiveTime::MIN)),
            Some(Stamp::Utc(d)) => Utc.from_utc_datetime(d),
            Some(Stamp::Zoned(d, _)) => crate::expand::instant(*d, zone),
            None => Utc::now(),
        }
    };
    Ok(Draft {
        id: f.uid.clone(),
        new_id: f.new_id.clone(),
        calendar_id,
        title: e.summary.clone(),
        starts_at: at(&e.start),
        ends_at: at(&e.end),
        all_day: f.all_day,
        location: e.location.clone(),
        notes: e.description.clone(),
        keep: f.keep.clone().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expand::expand;

    fn ev(starts: &str, ends: &str, all_day: bool, repeat: &str) -> RemoteEvent {
        RemoteEvent {
            id: "e1".into(),
            calendar_id: "c1".into(),
            birthday: false,
            birth_year_known: false,
            title: "Standup".into(),
            starts_at: DateTime::parse_from_rfc3339(starts)
                .unwrap()
                .with_timezone(&Utc),
            ends_at: DateTime::parse_from_rfc3339(ends)
                .unwrap()
                .with_timezone(&Utc),
            all_day,
            repeat: repeat.into(),
            repeat_until: None,
            location: String::new(),
            notes: String::new(),
        }
    }

    fn days(e: &RemoteEvent, from: (i32, u32, u32), to: (i32, u32, u32)) -> Vec<String> {
        let cal = RemoteCalendar {
            id: "c1".into(),
            name: "Work".into(),
            writable: true,
            owner: true,
            active: true,
            feed: false,
            feed_url: None,
            feed_error: None,
        };
        let snap = Snapshot {
            calendars: vec![cal.clone()],
            events: vec![e.clone()],
            tasks: vec![],
        };
        let zone: Tz = "Europe/Tallinn".parse().unwrap();
        let feed = crate::ics::parse(&snap.feed(&cal, zone));
        let d = |(y, m, d)| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        expand(&feed, 0, d(from), d(to), zone)
            .iter()
            .map(|i| i.start.format("%Y-%m-%d %H:%M").to_string())
            .collect()
    }

    #[test]
    fn reads_the_server_json() {
        let v: Value = serde_json::from_str(
            r#"{"calendars":[{"id":"c1","name":"Work","role":"owner","listed":true,"active":true},
                {"id":"c2","name":"Team","role":"view","listed":true,"active":false},
                {"id":"c3","name":"Hidden","role":"view","listed":false,"active":true}],
               "events":[{"id":"e1","calendarId":"c1","kind":"birthday","birthYearKnown":false,"title":"Mari",
                "startsAt":"2000-03-01T00:00:00.000Z","endsAt":"2000-03-02T00:00:00.000Z","allDay":true,
                "repeat":"yearly","repeatUntil":null,"location":"","notes":""}],
               "tasks":[{"pageId":"p1","title":"Call the bank","done":false,"late":true,
                "when":{"date":"2026-12-16","time":"09:30","endDate":null,"endTime":null,"remind":null}}]}"#,
        )
        .unwrap();
        let s = Snapshot::parse(&v);
        assert_eq!(s.calendars.len(), 2);
        assert!(s.calendars[0].writable && !s.calendars[1].writable && !s.calendars[1].active);
        assert!(s.events[0].birthday);
        let t = s.task("p1").unwrap();
        assert_eq!(
            (t.title.as_str(), t.done, t.late),
            ("Call the bank", Some(false), true)
        );
        assert_eq!(t.when["time"], "09:30");
        assert_eq!(
            notes_page_url("https://calendar.soroi.dev", "p1"),
            "https://notes.soroi.dev/p/p1"
        );
        assert_eq!(
            s.calendar("soroi:c2").map(|c| c.name.as_str()),
            Some("Team")
        );
    }

    #[test]
    fn calendars_from_a_link_are_read_only() {
        let s = Snapshot::parse(&json!({
            "calendars": [
                { "id": "c1", "name": "Trenn", "role": "owner", "listed": true, "active": true,
                  "feed": true, "feedUrl": "https://example.com/a.ics", "feedError": null },
                { "id": "c2", "name": "Personal", "role": "owner", "listed": true, "active": true,
                  "feed": false, "feedUrl": null, "feedError": null }
            ],
            "events": []
        }));
        assert!(s.calendars[0].feed && !s.calendars[0].writable);
        assert_eq!(
            s.calendars[0].feed_url.as_deref(),
            Some("https://example.com/a.ics")
        );
        assert_eq!(s.home().map(|c| c.id.as_str()), Some("c2"));
        assert!(
            is_web_feed("https://x") && !is_web_feed("/home/me/a.ics") && !is_web_feed("demo:work")
        );
    }

    #[test]
    fn home_is_the_own_personal_calendar() {
        let cal = |id: &str, name: &str, role: &str| json!({ "id": id, "name": name, "role": role, "listed": true, "active": true });
        let snap = |cals: Vec<Value>| Snapshot::parse(&json!({ "calendars": cals, "events": [] }));
        let s = snap(vec![
            cal("c1", "Team", "edit"),
            cal("c2", "Work", "owner"),
            cal("c3", "Personal", "owner"),
        ]);
        assert_eq!(s.home().map(|c| c.id.as_str()), Some("c3"));
        let s = snap(vec![
            cal("c1", "Personal", "edit"),
            cal("c2", "Work", "owner"),
        ]);
        assert_eq!(s.home().map(|c| c.id.as_str()), Some("c2"));
        assert!(snap(vec![cal("c1", "Personal", "edit")]).home().is_none());
    }

    #[test]
    fn local_events_become_new_soroi_events() {
        let zone: Tz = "Europe/Tallinn".parse().unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let mut f = Form::new(day, day.and_hms_opt(8, 0, 0).unwrap());
        f.title = "Saiad".into();
        f.remind = Some(10);
        let e = f.event(zone.name()).unwrap();
        let d = draft_of_local(&e, "c9", zone).unwrap();
        assert_eq!(d.id, None);
        assert_eq!(d.calendar_id, "c9");
        assert_eq!(iso(&d.starts_at), "2026-12-07T07:00:00.000Z");
        assert_eq!(iso(&d.ends_at), "2026-12-07T08:00:00.000Z");
    }

    #[test]
    fn timed_series_keep_the_wall_clock_over_dst() {
        // 09:00 in Tallinn is 06:00 UTC in summer and 07:00 UTC in winter.
        let mut e = ev(
            "2026-10-20T06:00:00Z",
            "2026-10-20T06:15:00Z",
            false,
            "weekly",
        );
        e.repeat_until = Some("2026-11-03".into());
        assert_eq!(
            days(&e, (2026, 10, 1), (2026, 12, 1)),
            ["2026-10-20 09:00", "2026-10-27 09:00", "2026-11-03 09:00"]
        );
    }

    #[test]
    fn month_ends_like_the_web() {
        let e = ev(
            "2026-01-31T00:00:00Z",
            "2026-02-01T00:00:00Z",
            true,
            "monthly",
        );
        assert_eq!(
            days(&e, (2026, 1, 1), (2026, 5, 1)),
            [
                "2026-01-31 00:00",
                "2026-02-28 00:00",
                "2026-03-31 00:00",
                "2026-04-30 00:00"
            ]
        );
        let leap = ev(
            "2000-02-29T00:00:00Z",
            "2000-03-01T00:00:00Z",
            true,
            "yearly",
        );
        assert_eq!(
            days(&leap, (2027, 1, 1), (2029, 1, 1)),
            ["2027-02-28 00:00", "2028-02-29 00:00"]
        );
    }

    #[test]
    fn single_events_show_in_local_time() {
        let e = ev(
            "2026-12-01T11:00:00Z",
            "2026-12-01T12:30:00Z",
            false,
            "none",
        );
        assert_eq!(days(&e, (2026, 12, 1), (2026, 12, 2)), ["2026-12-01 13:00"]);
    }

    #[test]
    fn a_new_form_keeps_one_id() {
        let zone: Tz = "Europe/Tallinn".parse().unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let now = day.and_hms_opt(8, 0, 0).unwrap();
        let mut f = Form::new(day, now);
        f.title = "Dentist".into();
        f.cal = url_of("c1");
        let first = draft_of(&f, zone).unwrap().new_id;
        f.title = "Dentist, later".into();
        assert_eq!(draft_of(&f, zone).unwrap().new_id, first);
        assert_ne!(Form::new(day, now).new_id, first);
    }

    #[test]
    fn form_round_trip() {
        let zone: Tz = "Europe/Tallinn".parse().unwrap();
        let e = ev(
            "2026-12-01T11:00:00Z",
            "2026-12-01T12:30:00Z",
            false,
            "daily",
        );
        let f = form_of(&e, zone);
        assert_eq!(
            (f.date.as_str(), f.start.as_str(), f.end.as_str()),
            ("2026-12-01", "13:00", "14:30")
        );
        let d = draft_of(&f, zone).unwrap();
        assert_eq!((d.starts_at, d.ends_at), (e.starts_at, e.ends_at));
        assert_eq!(d.keep.repeat, "daily");
        assert_eq!(d.id.as_deref(), Some("e1"));
        let mut day = f.clone();
        day.all_day = true;
        let d = draft_of(&day, zone).unwrap();
        assert_eq!(iso(&d.starts_at), "2026-12-01T00:00:00.000Z");
        assert_eq!(iso(&d.ends_at), "2026-12-02T00:00:00.000Z");
    }

    #[test]
    fn reconcile_adds_renames_and_drops() {
        let mut s = Settings::default();
        s.calendars.push(Calendar {
            name: "Old".into(),
            url: "soroi:gone".into(),
            hue: crate::settings::Hue::Iris,
            on: true,
        });
        s.calendars.push(Calendar {
            name: "Mine".into(),
            url: "soroi:c1".into(),
            hue: crate::settings::Hue::Foam,
            on: false,
        });
        let remote = [
            RemoteCalendar {
                id: "c1".into(),
                name: "Work".into(),
                writable: true,
                owner: true,
                active: true,
                feed: false,
                feed_url: None,
                feed_error: None,
            },
            RemoteCalendar {
                id: "c2".into(),
                name: "Team".into(),
                writable: false,
                owner: false,
                active: false,
                feed: false,
                feed_url: None,
                feed_error: None,
            },
        ];
        assert_eq!(reconcile(&mut s, &remote), ["soroi:gone"]);
        assert_eq!(s.calendars.len(), 2);
        assert_eq!(
            (s.calendars[0].name.as_str(), s.calendars[0].on),
            ("Work", false)
        );
        assert_eq!(
            (s.calendars[1].url.as_str(), s.calendars[1].on),
            ("soroi:c2", false)
        );
    }

    #[test]
    fn superjson_marks_dates() {
        let b = superjson(json!({ "since": "x" }), &["since"]);
        assert_eq!(b["meta"]["values"]["since"][0], "Date");
        assert!(superjson(json!({}), &[]).get("meta").is_none());
        assert_eq!(trpc_result(401, ""), Err(ApiError::Unauthorized));
    }

    /// Runs against a Calendar server: `DAYGLASS_TEST_URL=… DAYGLASS_TEST_TOKEN=sc_… cargo test -p dayglass -- --ignored live`.
    #[test]
    #[ignore]
    fn live_round_trip() {
        let account = Account {
            server: std::env::var("DAYGLASS_TEST_URL").unwrap(),
            token: std::env::var("DAYGLASS_TEST_TOKEN").unwrap(),
            ..Account::default()
        };
        let api = Api::new(&account);
        let snap = api.fetch().unwrap();
        let cal = snap.calendars.iter().find(|c| c.writable).unwrap().clone();
        let zone: Tz = "Europe/Tallinn".parse().unwrap();
        let mut f = Form::new(
            NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 9)
                .unwrap()
                .and_hms_opt(8, 0, 0)
                .unwrap(),
        );
        f.title = "Dayglass live test".into();
        f.cal = url_of(&cal.id);
        api.save(&draft_of(&f, zone).unwrap()).unwrap();
        api.save(&draft_of(&f, zone).unwrap()).unwrap();
        let made = api.fetch().unwrap();
        let saved = made.events.iter().filter(|e| e.title == f.title).count();
        assert_eq!(saved, 1, "a save sent again makes no second event");
        let e = made
            .events
            .iter()
            .find(|e| e.title == "Dayglass live test")
            .unwrap()
            .clone();
        assert_eq!(e.starts_at.to_rfc3339(), "2026-12-09T07:00:00+00:00");
        let mut edit = form_of(&e, zone);
        edit.title = "Dayglass live test, moved".into();
        edit.start = "15:00".into();
        edit.end = "16:00".into();
        api.save(&draft_of(&edit, zone).unwrap()).unwrap();
        let moved = api.fetch().unwrap();
        let m = moved.event(&e.id).unwrap();
        assert_eq!(m.title, "Dayglass live test, moved");
        assert_eq!(m.starts_at.to_rfc3339(), "2026-12-09T13:00:00+00:00");
        // To a Notes task and back, with the same times.
        api.event_to_task(&e.id, zone).unwrap();
        let tasked = api.fetch().unwrap();
        assert!(tasked.event(&e.id).is_none());
        let t = tasked
            .tasks
            .iter()
            .find(|t| t.title == "Dayglass live test, moved")
            .unwrap()
            .clone();
        assert_eq!(
            (t.when["time"].as_str(), t.done),
            (Some("15:00"), Some(false))
        );
        api.set_task_done(&t, true).unwrap();
        assert_eq!(
            api.fetch().unwrap().task(&t.page_id).unwrap().done,
            Some(true)
        );
        api.task_to_event(&t.page_id, &cal.id, zone).unwrap();
        let back = api.fetch().unwrap();
        assert!(back.task(&t.page_id).is_none());
        let b = back
            .events
            .iter()
            .find(|e| e.title == "Dayglass live test, moved")
            .unwrap();
        assert_eq!(b.starts_at.to_rfc3339(), "2026-12-09T13:00:00+00:00");
        assert_eq!(b.ends_at.to_rfc3339(), "2026-12-09T14:00:00+00:00");
        api.delete(&b.id).unwrap();
        assert!(api.fetch().unwrap().event(&b.id).is_none());
        let bad = Api::new(&Account {
            token: "sc_wrong".into(),
            ..account
        });
        assert_eq!(bad.fetch(), Err(ApiError::Unauthorized));
    }
}
