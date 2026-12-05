//! HTTP on localhost: the HTML view of a mail for the browser, and the part of Mailpit's API that
//! tests use (list, search, read one, raw, delete). Paths and JSON field names follow Mailpit v1, so
//! test helpers written for Mailpit work against Mailroom.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::format;
use crate::store::{self, Addr, Mail, Store, Summary};

const MAX_BODY: usize = 1024 * 1024;

pub fn serve(listener: TcpListener, dir: PathBuf) {
    let dir = std::sync::Arc::new(dir);
    for conn in listener.incoming() {
        let Ok(conn) = conn else { continue };
        let dir = dir.clone();
        let _ = thread::Builder::new().name("http".into()).spawn(move || {
            let _ = conn.set_read_timeout(Some(Duration::from_secs(30)));
            let _ = handle(conn, &dir);
        });
    }
}

struct Request {
    method: String,
    path: String,
    query: String,
    body: Vec<u8>,
}

struct Response {
    status: u16,
    ctype: String,
    body: Vec<u8>,
    extra: Vec<(String, String)>,
}

impl Response {
    fn json(v: &Value) -> Response {
        Response { status: 200, ctype: "application/json".into(), body: v.to_string().into_bytes(), extra: vec![] }
    }

    fn text(status: u16, s: &str) -> Response {
        Response { status, ctype: "text/plain; charset=utf-8".into(), body: s.as_bytes().to_vec(), extra: vec![] }
    }

    fn html(s: String) -> Response {
        Response { status: 200, ctype: "text/html; charset=utf-8".into(), body: s.into_bytes(), extra: vec![] }
    }

    fn not_found() -> Response {
        Response::text(404, "not found")
    }
}

fn handle(conn: TcpStream, dir: &std::path::Path) -> std::io::Result<()> {
    let mut out = conn.try_clone()?;
    let mut input = BufReader::new(conn);
    let Some(req) = read_request(&mut input)? else {
        return Ok(());
    };
    let resp = route(&req, dir);
    let reason = match resp.status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n",
        resp.status,
        resp.ctype,
        resp.body.len()
    );
    for (k, v) in &resp.extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    out.write_all(head.as_bytes())?;
    if req.method != "HEAD" {
        out.write_all(&resp.body)?;
    }
    out.flush()
}

fn read_request(input: &mut impl BufRead) -> std::io::Result<Option<Request>> {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut it = line.split_whitespace();
    let (Some(method), Some(target)) = (it.next(), it.next()) else { return Ok(None) };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if input.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; len.min(MAX_BODY)];
    input.read_exact(&mut body)?;
    Ok(Some(Request { method: method.to_string(), path: path.to_string(), query: query.to_string(), body }))
}

fn param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == key).then(|| decode_url(v))
    })
}

fn decode_url(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn route(req: &Request, dir: &std::path::Path) -> Response {
    let mut st = Store::open(dir.to_path_buf());
    let segs: Vec<&str> = req.path.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    let m = req.method.as_str();
    let get = m == "GET" || m == "HEAD";
    match segs.as_slice() {
        [] if get => index(&mut st),
        ["api", "v1", "info"] if get => {
            let list = st.list();
            let unread = list.iter().filter(|s| !s.read).count();
            Response::json(&json!({
                "Version": format!("mailroom {}", env!("CARGO_PKG_VERSION")),
                "App": "mailroom", "Messages": list.len(), "Unread": unread,
            }))
        }
        ["api", "v1", "messages"] if get => listing(st.list(), "", &req.query),
        ["api", "v1", "search"] if get => {
            let q = param(&req.query, "query").unwrap_or_default();
            listing(st.list(), &q, &req.query)
        }
        ["api", "v1", "messages"] if m == "DELETE" => {
            let ids = ids_in(&req.body);
            if ids.is_empty() {
                st.remove_all();
            } else {
                ids.iter().for_each(|id| {
                    st.remove(id);
                });
            }
            Response::text(200, "ok")
        }
        ["api", "v1", "search"] if m == "DELETE" => {
            let q = param(&req.query, "query").unwrap_or_default();
            st.list().iter().filter(|s| store::matches(s, &q)).for_each(|s| {
                st.remove(&s.id);
            });
            Response::text(200, "ok")
        }
        ["api", "v1", "messages"] if m == "PUT" => {
            let v: Value = serde_json::from_slice(&req.body).unwrap_or_default();
            let read = v["Read"].as_bool().unwrap_or(true);
            let ids = ids_in(&req.body);
            let all: Vec<String> = if ids.is_empty() { st.list().into_iter().map(|s| s.id).collect() } else { ids };
            all.iter().for_each(|id| {
                st.set_read(id, read);
            });
            Response::text(200, "ok")
        }
        ["api", "v1", "message", id, rest @ ..] if get => {
            let Some(mail) = find(&mut st, id) else { return Response::not_found() };
            match rest {
                [] => {
                    st.set_read(&mail.summary.id, true);
                    Response::json(&message_json(&mail))
                }
                ["raw"] => Response::text(200, &String::from_utf8_lossy(&mail.raw)),
                ["headers"] => {
                    let mut map = serde_json::Map::new();
                    for (k, v) in &mail.headers {
                        let e = map.entry(k.clone()).or_insert_with(|| Value::Array(vec![]));
                        if let Value::Array(a) = e {
                            a.push(Value::String(v.clone()));
                        }
                    }
                    Response::json(&Value::Object(map))
                }
                ["part", part] => part_response(&mail, part),
                _ => Response::not_found(),
            }
        }
        ["view", file] if get => {
            let (id, ext) = file.rsplit_once('.').unwrap_or((file, "html"));
            let Some(mail) = find(&mut st, id) else { return Response::not_found() };
            match ext {
                "html" => Response::html(view_html(&mail)),
                "txt" => Response::text(200, &mail.readable()),
                "raw" | "eml" => Response::text(200, &String::from_utf8_lossy(&mail.raw)),
                _ => Response::not_found(),
            }
        }
        _ if get => Response::not_found(),
        _ => Response::text(405, "method not allowed"),
    }
}

/// An id, or `latest` for the newest mail, as in Mailpit.
fn find(st: &mut Store, id: &str) -> Option<Mail> {
    if id == "latest" {
        let first = st.list().into_iter().next()?;
        return st.load(&first.id);
    }
    st.load(id)
}

fn ids_in(body: &[u8]) -> Vec<String> {
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    v["IDs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn addr_json(a: &Addr) -> Value {
    json!({ "Name": a.name, "Address": a.address })
}

fn addrs_json(l: &[Addr]) -> Value {
    Value::Array(l.iter().map(addr_json).collect())
}

fn summary_json(s: &Summary) -> Value {
    json!({
        "ID": s.id, "MessageID": s.message_id, "Read": s.read,
        "From": addr_json(&s.from), "To": addrs_json(&s.to), "Cc": addrs_json(&s.cc),
        "Bcc": addrs_json(&s.bcc), "ReplyTo": addrs_json(&s.reply_to),
        "Subject": s.subject, "Created": format::rfc3339(s.received), "Username": "",
        "Tags": [], "Size": s.size, "Attachments": s.attachments, "Snippet": s.snippet,
    })
}

fn listing(all: Vec<Summary>, query: &str, params: &str) -> Response {
    let total = all.len();
    let unread = all.iter().filter(|s| !s.read).count();
    let hits: Vec<&Summary> = all.iter().filter(|s| store::matches(s, query)).collect();
    let start: usize = param(params, "start").and_then(|v| v.parse().ok()).unwrap_or(0);
    let limit: usize = param(params, "limit").and_then(|v| v.parse().ok()).filter(|n| *n > 0).unwrap_or(50);
    let page: Vec<Value> = hits.iter().skip(start).take(limit).map(|s| summary_json(s)).collect();
    Response::json(&json!({
        "total": total, "unread": unread, "count": page.len(),
        "messages_count": hits.len(), "messages_unread": hits.iter().filter(|s| !s.read).count(),
        "start": start, "tags": [], "messages": page,
    }))
}

fn message_json(m: &Mail) -> Value {
    let s = &m.summary;
    let part = |p: &store::Part| {
        json!({
            "PartID": p.id.to_string(), "FileName": p.name, "ContentType": p.ctype,
            "ContentID": p.cid, "Size": p.size,
        })
    };
    json!({
        "ID": s.id, "MessageID": s.message_id, "Read": true,
        "From": addr_json(&s.from), "To": addrs_json(&s.to), "Cc": addrs_json(&s.cc),
        "Bcc": addrs_json(&s.bcc), "ReplyTo": addrs_json(&s.reply_to),
        "ReturnPath": m.return_path, "Subject": s.subject,
        "Date": format::rfc3339(m.date.unwrap_or(s.received)), "Created": format::rfc3339(s.received),
        "Tags": [], "Username": "", "Text": m.text, "HTML": m.html.clone().unwrap_or_default(), "Size": s.size,
        "Inline": m.parts.iter().filter(|p| p.inline).map(part).collect::<Vec<_>>(),
        "Attachments": m.files().map(part).collect::<Vec<_>>(),
    })
}

fn part_response(m: &Mail, part: &str) -> Response {
    let Some(p) = part.parse::<usize>().ok().and_then(|n| m.parts.iter().find(|p| p.id == n)) else {
        return Response::not_found();
    };
    let Some(body) = m.part_bytes(p.id) else { return Response::not_found() };
    let name = p.name.replace(['"', '\r', '\n'], "");
    Response {
        status: 200,
        ctype: p.ctype.clone(),
        body,
        extra: vec![("Content-Disposition".into(), format!("inline; filename=\"{name}\""))],
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The mail's HTML as sent, with inline images. A text-only mail shows as preformatted text.
pub fn view_html(m: &Mail) -> String {
    m.html_page().unwrap_or_else(|| {
        format!(
            "<!doctype html><meta charset=utf-8><title>{}</title><pre style=\"white-space:pre-wrap;font:14px/1.5 monospace;margin:24px\">{}</pre>",
            escape(&m.summary.subject),
            escape(&m.readable())
        )
    })
}

fn index(st: &mut Store) -> Response {
    let rows: String = st
        .list()
        .iter()
        .map(|s| {
            format!(
                "<tr><td>{}</td><td><a href=\"/view/{}.html\">{}</a></td><td>{}</td></tr>",
                escape(s.from.label()),
                s.id,
                escape(if s.subject.is_empty() { "(no subject)" } else { &s.subject }),
                format::long_time(s.received)
            )
        })
        .collect();
    Response::html(format!(
        "<!doctype html><meta charset=utf-8><title>Mailroom</title><style>body{{font:14px/1.5 sans-serif;margin:32px;color:#222}}td{{padding:4px 16px 4px 0}}</style><h1>Mailroom</h1><p>Open the Mailroom app to read mail. API: <code>/api/v1/messages</code>, <code>/api/v1/message/latest</code>.</p><table>{rows}</table>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(dir: &std::path::Path, method: &str, target: &str, body: &str) -> Response {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let req = Request { method: method.into(), path: path.into(), query: query.into(), body: body.into() };
        route(&req, dir)
    }

    #[test]
    fn mailpit_api() {
        let dir = std::env::temp_dir().join(format!("mailroom-http-{}", std::process::id()));
        let st = Store::open(dir.clone());
        st.save(b"Subject: First\r\nTo: a@x.test\r\n\r\none\r\n", "app@x.test", &["a@x.test".into()], 0).unwrap();
        thread::sleep(Duration::from_millis(5));
        st.save(b"Subject: Reset code 1234\r\nTo: b@x.test\r\n\r\ntwo\r\n", "app@x.test", &["b@x.test".into()], 0)
            .unwrap();
        let v: Value = serde_json::from_slice(&get(&dir, "GET", "/api/v1/messages", "").body).unwrap();
        assert_eq!(v["total"], 2);
        assert_eq!(v["messages"][0]["Subject"], "Reset code 1234");
        let v: Value = serde_json::from_slice(&get(&dir, "GET", "/api/v1/search?query=to%3Aa%40x", "").body).unwrap();
        assert_eq!(v["messages_count"], 1);
        let r = get(&dir, "GET", "/api/v1/message/latest", "");
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["To"][0]["Address"], "b@x.test");
        assert!(v["Text"].as_str().unwrap().contains("two"));
        let v: Value = serde_json::from_slice(&get(&dir, "GET", "/api/v1/info", "").body).unwrap();
        assert_eq!(v["Unread"], 1);
        assert_eq!(get(&dir, "GET", "/api/v1/message/nope", "").status, 404);
        assert_eq!(get(&dir, "GET", "/api/v1/message/..%2Fx", "").status, 404);
        get(&dir, "DELETE", "/api/v1/messages", "");
        let v: Value = serde_json::from_slice(&get(&dir, "GET", "/api/v1/messages", "").body).unwrap();
        assert_eq!(v["total"], 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn url_decoding() {
        assert_eq!(decode_url("to%3Aann+x%"), "to:ann x%");
    }
}
