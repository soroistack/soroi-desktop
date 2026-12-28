//! Token use per day from Claude Code's session files (`<config>/projects/**/*.jsonl`).
//! The files only grow, so each scan reads only the bytes added since the last one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub requests: u64,
    pub input: u64,
    pub output: u64,
    /// Cache writes for 5 minutes and for 1 hour. A 1 hour write costs more.
    pub write_5m: u64,
    pub write_1h: u64,
    pub read: u64,
}

impl Counts {
    pub fn add(&mut self, o: &Counts) {
        self.requests += o.requests;
        self.input += o.input;
        self.output += o.output;
        self.write_5m += o.write_5m;
        self.write_1h += o.write_1h;
        self.read += o.read;
    }

    /// Tokens weighted by their API price relative to fresh input, so one number tracks what
    /// fills the limits. Cache reads are cheap and output is dear.
    pub fn weighted(&self) -> f64 {
        self.kinds().iter().map(|k| k.1).sum()
    }

    /// What the tokens would cost on the Claude API, in US dollars. Cache writes cost 1.25x
    /// input for 5 minutes and 2x for 1 hour.
    pub fn dollars(&self, model: &str) -> f64 {
        let (input, output, read) = price(model);
        let write = 1.25 * self.write_5m as f64 + 2.0 * self.write_1h as f64;
        (input * (self.input as f64 + write) + output * self.output as f64 + read * self.read as f64) / 1e6
    }

    /// Raw and weighted tokens for cache reads, cache writes, fresh input and output.
    pub fn kinds(&self) -> [(u64, f64); 4] {
        [
            (self.read, 0.1 * self.read as f64),
            (self.write_5m + self.write_1h, 1.25 * self.write_5m as f64 + 2.0 * self.write_1h as f64),
            (self.input, self.input as f64),
            (self.output, 5.0 * self.output as f64),
        ]
    }
}

/// API list prices per million tokens: input, output, cache read (as of 2026-11). Haiku 5.5
/// costs 5x more for prompts over 100k tokens; the counts do not keep prompt sizes, so that is left out.
fn price(model: &str) -> (f64, f64, f64) {
    let name = crate::format::model_name(model);
    match name.as_str() {
        "Fable 5.2" | "Mythos 5.2" => (8.0, 40.0, 0.2),
        "Fable 5.1" | "Mythos 5.1" => (10.0, 50.0, 0.25),
        "Fable 5" | "Mythos 5" => (10.0, 50.0, 1.0),
        "Opus 5.5" => (4.0, 20.0, 0.2),
        "Opus 5" | "Opus 4.8" | "Opus 4.7" | "Opus 4.6" | "Opus 4.5" => (5.0, 25.0, 0.5),
        "Sonnet 5.5" => (2.0, 10.0, 0.1),
        "Sonnet 5" => (2.0, 10.0, 0.2),
        "Haiku 4.5" => (1.0, 5.0, 0.1),
        n if n.starts_with("Haiku") => (0.1, 0.5, 0.01),
        n if n.starts_with("Sonnet") => (3.0, 15.0, 0.3),
        n if n.starts_with("Fable") || n.starts_with("Mythos") => (8.0, 40.0, 0.2),
        _ => (4.0, 20.0, 0.2),
    }
}

/// What one session file holds, by local day and model.
#[derive(Default)]
struct File {
    read_to: u64,
    session: String,
    entrypoint: String,
    last_id: String,
    days: BTreeMap<(i64, String), Counts>,
    /// The first thing you wrote in the session, cut to PROMPT_MAX characters.
    prompt: String,
    first_at: i64,
    last_at: i64,
}

const PROMPT_MAX: usize = 200;
/// Bump when the saved counts change meaning, so old caches are read again from the start.
const CACHE_VERSION: u64 = 1;

/// Where the counts are saved between runs.
pub fn cache_path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("soroi-dispatch").join("tokens.json"))
}

/// A main session (not an agent's): what it started with and when it ran.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: String,
    pub entrypoint: String,
    pub prompt: String,
    pub first_at: i64,
    pub last_at: i64,
}

/// One bucket of the result: a local day (days since 1970), the session and how it ran, the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub day: i64,
    pub session: String,
    pub entrypoint: String,
    pub model: String,
    pub counts: Counts,
}

#[derive(Default)]
pub struct Scanner {
    files: HashMap<PathBuf, File>,
}

impl Scanner {
    /// Reads new lines of every session file under `roots`, on a few threads. Folders reached
    /// twice (a symlink) count once. Files Claude Code has deleted keep their counts.
    pub fn scan(&mut self, roots: &[PathBuf]) {
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        for root in roots {
            let Ok(root) = root.canonicalize() else { continue };
            if seen.insert(root.clone()) {
                paths.extend(jsonl_files(&root));
            }
        }
        let mut work: Vec<(PathBuf, File)> = paths
            .into_iter()
            .map(|p| {
                let f = self.files.remove(&p).unwrap_or_default();
                (p, f)
            })
            .collect();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4);
        let per = work.len().div_ceil(threads).max(1);
        std::thread::scope(|sc| {
            for chunk in work.chunks_mut(per) {
                sc.spawn(move || {
                    for (path, f) in chunk {
                        read_new(path, f);
                    }
                });
            }
        });
        self.files.extend(work);
    }

    /// The counts saved by an earlier run, so only new lines need reading.
    pub fn load(path: &Path) -> Scanner {
        let Ok(text) = std::fs::read_to_string(path) else { return Scanner::default() };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { return Scanner::default() };
        if v.get("v").and_then(Value::as_u64) != Some(CACHE_VERSION) {
            return Scanner::default();
        }
        let mut files = HashMap::new();
        for (p, f) in v.get("files").and_then(Value::as_object).into_iter().flatten() {
            let s = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            let n = |k: &str| f.get(k).and_then(Value::as_i64).unwrap_or_default();
            let mut days = BTreeMap::new();
            for d in f.get("d").and_then(Value::as_array).into_iter().flatten() {
                let Some(a) = d.as_array() else { continue };
                let u = |i: usize| a.get(i).and_then(Value::as_u64).unwrap_or_default();
                let model = a.get(1).and_then(Value::as_str).unwrap_or_default().to_string();
                let c =
                    Counts { requests: u(2), input: u(3), output: u(4), write_5m: u(5), write_1h: u(6), read: u(7) };
                days.insert((a.first().and_then(Value::as_i64).unwrap_or_default(), model), c);
            }
            let file = File {
                read_to: n("r") as u64,
                session: s("s"),
                entrypoint: s("e"),
                last_id: s("l"),
                days,
                prompt: s("p"),
                first_at: n("f"),
                last_at: n("t"),
            };
            files.insert(PathBuf::from(p), file);
        }
        Scanner { files }
    }

    pub fn save(&self, path: &Path) {
        let files: serde_json::Map<String, Value> = self
            .files
            .iter()
            .map(|(p, f)| {
                let d: Vec<Value> = f
                    .days
                    .iter()
                    .map(|((day, m), c)| {
                        serde_json::json!([day, m, c.requests, c.input, c.output, c.write_5m, c.write_1h, c.read])
                    })
                    .collect();
                let v = serde_json::json!({
                    "r": f.read_to, "s": f.session, "e": f.entrypoint, "l": f.last_id,
                    "p": f.prompt, "f": f.first_at, "t": f.last_at, "d": d,
                });
                (p.display().to_string(), v)
            })
            .collect();
        let v = serde_json::json!({ "v": CACHE_VERSION, "files": files });
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, v.to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for f in self.files.values() {
            for ((day, model), c) in &f.days {
                out.push(Row {
                    day: *day,
                    session: f.session.clone(),
                    entrypoint: f.entrypoint.clone(),
                    model: model.clone(),
                    counts: *c,
                });
            }
        }
        out
    }

    pub fn sessions(&self) -> Vec<Session> {
        self.files
            .values()
            .filter(|f| !f.prompt.is_empty())
            .map(|f| Session {
                id: f.session.clone(),
                entrypoint: f.entrypoint.clone(),
                prompt: f.prompt.clone(),
                first_at: f.first_at,
                last_at: f.last_at,
            })
            .collect()
    }
}

/// The projects folders of all logins: `<config dir>/projects`.
pub fn roots(accounts: &[crate::accounts::Account], home: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        accounts.iter().map(|a| a.dir.clone().unwrap_or_else(|| home.join(".claude")).join("projects")).collect();
    v.push(home.join(".claude").join("projects"));
    v
}

fn jsonl_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file() && p.extension().is_some_and(|x| x == "jsonl") {
                out.push(p);
            }
        }
    }
    out
}

fn read_new(path: &Path, f: &mut File) {
    let Ok(len) = std::fs::metadata(path).map(|m| m.len()) else { return };
    if len < f.read_to {
        // Rewritten from the start: read it all again.
        *f = File::default();
    }
    if len == f.read_to {
        return;
    }
    let Ok(mut file) = std::fs::File::open(path) else { return };
    if file.seek(SeekFrom::Start(f.read_to)).is_err() {
        return;
    }
    let mut buf = Vec::new();
    if file.take(len - f.read_to).read_to_end(&mut buf).is_err() {
        return;
    }
    // A half-written last line is read again next time, whole.
    let end = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    f.read_to += end as u64;
    for line in buf[..end].split(|&b| b == b'\n') {
        if let Ok(line) = std::str::from_utf8(line) {
            take_line(line, f);
        }
    }
}

/// The string value of the last `"key":"…"` in the line. Keys inside string values are escaped,
/// so a raw match is a real key.
fn string_at<'a>(line: &'a str, key: &str, last: bool) -> Option<&'a str> {
    let pat = format!("\"{key}\":\"");
    let i = if last { line.rfind(&pat)? } else { line.find(&pat)? } + pat.len();
    let rest = &line[i..];
    Some(&rest[..rest.find('"')?])
}

fn take_line(line: &str, f: &mut File) {
    if f.session.is_empty()
        && let Some(s) = string_at(line, "sessionId", true)
    {
        f.session = s.to_string();
    }
    if f.entrypoint.is_empty()
        && let Some(s) = string_at(line, "entrypoint", true)
    {
        f.entrypoint = s.to_string();
    }
    if let Some(at) = string_at(line, "timestamp", true).and_then(unix) {
        if f.first_at == 0 {
            f.first_at = at;
        }
        f.last_at = f.last_at.max(at);
    }
    if f.prompt.is_empty() && line.contains("\"type\":\"user\"") && line.contains("\"isSidechain\":false") {
        f.prompt = first_prompt(line).unwrap_or_default();
    }
    // An assistant line starts with its message: model, id, then role, before any content.
    let mut cut = line.len().min(400);
    while !line.is_char_boundary(cut) {
        cut -= 1;
    }
    let head = &line[..cut];
    if !head.contains("\"role\":\"assistant\"") {
        return;
    }
    let (Some(model), Some(id)) = (string_at(head, "model", false), string_at(head, "id", false)) else { return };
    // Claude Code writes one line per content block of a reply, each with the reply's usage.
    if model.starts_with('<') || id == f.last_id {
        return;
    }
    let Some(day) = string_at(line, "timestamp", true).and_then(local_day) else { return };
    // The message's usage comes after its content, and the fields after the message hold none.
    let Some(at) = line.rfind("\"usage\":{") else { return };
    let mut it = serde_json::Deserializer::from_str(&line[at + 8..]).into_iter::<Value>();
    let Some(Ok(u)) = it.next() else { return };
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    let write = n("cache_creation_input_tokens");
    let write_1h = u.pointer("/cache_creation/ephemeral_1h_input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let c = Counts {
        requests: 1,
        input: n("input_tokens"),
        output: n("output_tokens"),
        write_5m: write.saturating_sub(write_1h),
        write_1h,
        read: n("cache_read_input_tokens"),
    };
    f.last_id = id.to_string();
    f.days.entry((day, model.to_string())).or_default().add(&c);
}

/// The text of a user line you typed. Tool results and Claude Code's own notes (`<...>`) give None.
fn first_prompt(line: &str) -> Option<String> {
    if line.contains("\"isMeta\":true") || line.len() > 4 << 20 {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let c = v.pointer("/message/content")?;
    let text = match c {
        Value::String(s) => s.as_str(),
        Value::Array(a) => a.iter().find_map(|b| {
            (b.get("type").and_then(Value::as_str) == Some("text"))
                .then(|| b.get("text").and_then(Value::as_str))
                .flatten()
        })?,
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty() && !text.starts_with('<')).then(|| text.chars().take(PROMPT_MAX).collect())
}

/// `2026-12-07T17:08:46.341Z` as a local day number (days since 1970-01-01).
fn local_day(ts: &str) -> Option<i64> {
    let at = unix(ts)?;
    Some(day_of(at))
}

/// The local day number of a Unix time.
pub fn day_of(at: i64) -> i64 {
    let tm = crate::usage::local(at);
    (at + tm.tm_gmtoff).div_euclid(86_400)
}

pub fn unix(ts: &str) -> Option<i64> {
    let b = ts.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |r: std::ops::Range<usize>| ts.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, s) = (num(11..13)?, num(14..16)?, num(17..19)?);
    Some(days_from_civil(y, m, d) * 86_400 + h * 3600 + mi * 60 + s)
}

/// Days since 1970-01-01 for a calendar date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, ts: &str, out: u64) -> String {
        format!(
            r#"{{"parentUuid":"p","isSidechain":false,"message":{{"model":"claude-opus-5-5","id":"{id}","type":"message","role":"assistant","content":[{{"type":"tool_use","input":{{"usage":{{"x":1}}}}}}],"usage":{{"input_tokens":2,"cache_creation_input_tokens":100,"cache_read_input_tokens":1000,"output_tokens":{out},"cache_creation":{{"ephemeral_1h_input_tokens":60,"ephemeral_5m_input_tokens":40}}}}}},"type":"assistant","timestamp":"{ts}","entrypoint":"sdk-cli","sessionId":"s1"}}"#
        )
    }

    #[test]
    fn reads_usage_once_per_reply() {
        let dir = std::env::temp_dir().join(format!("dispatch-tokens-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("p")).unwrap();
        let path = dir.join("p").join("s1.jsonl");
        let user = r#"{"type":"user","message":{"role":"user","content":"hi"},"toolUseResult":{"usage":{"output_tokens":9}},"isSidechain":false,"sessionId":"s1"}"#;
        let a = line("m1", "2026-12-07T10:00:00.000Z", 5);
        std::fs::write(&path, format!("{user}\n{a}\n{a}\n")).unwrap();
        let mut s = Scanner::default();
        s.scan(std::slice::from_ref(&dir));
        let rows = s.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(s.sessions()[0].prompt, "hi");
        let r = &rows[0];
        assert_eq!((r.session.as_str(), r.entrypoint.as_str(), r.model.as_str()), ("s1", "sdk-cli", "claude-opus-5-5"));
        assert_eq!(r.counts, Counts { requests: 1, input: 2, output: 5, write_5m: 40, write_1h: 60, read: 1000 });
        // A half-written line waits for its end.
        let b = line("m2", "2026-12-07T11:00:00.000Z", 7);
        let (one, two) = b.split_at(50);
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(one.as_bytes()).unwrap();
        s.scan(std::slice::from_ref(&dir));
        assert_eq!(s.rows()[0].counts.requests, 1);
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(format!("{two}\n").as_bytes()).unwrap();
        s.scan(&[dir.clone(), dir.clone()]);
        assert_eq!(s.rows()[0].counts.output, 12);
        assert_eq!(s.rows()[0].counts.requests, 2);
        let cache = dir.join("tokens.json");
        s.save(&cache);
        let mut again = Scanner::load(&cache);
        assert_eq!(again.rows(), s.rows());
        assert_eq!(again.sessions(), s.sessions());
        again.scan(std::slice::from_ref(&dir));
        assert_eq!(again.rows()[0].counts.requests, 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    use std::io::Write;

    #[test]
    fn dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(unix("1970-01-02T00:00:01.5Z"), Some(86_401));
        assert_eq!(unix("bad"), None);
        let c = Counts { requests: 1, input: 1, output: 1, write_5m: 4, write_1h: 1, read: 10 };
        assert_eq!(c.weighted(), 1.0 + 5.0 + 5.0 + 2.0 + 1.0);
    }
}
