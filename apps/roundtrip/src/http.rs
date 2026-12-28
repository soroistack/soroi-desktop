//! Sends one request.

use std::io::Read;
use std::time::{Duration, Instant};

use ureq::tls::TlsConfig;

const TIMEOUT: Duration = Duration::from_secs(60);
/// The part of a longer answer after this is not read.
const MAX_BODY: u64 = 20 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub ms: u64,
    /// The body was longer than the part in `body`.
    pub cut: bool,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.as_str())
    }
}

/// Cookies per host, as long as the window or the command runs.
#[derive(Clone, Debug, Default)]
pub struct Jar(Vec<(String, String, String)>);

impl Jar {
    pub fn header(&self, url: &str) -> Option<String> {
        let host = host(url);
        let all: Vec<String> = self.0.iter().filter(|c| c.0 == host).map(|c| format!("{}={}", c.1, c.2)).collect();
        (!all.is_empty()).then(|| all.join("; "))
    }

    pub fn get(&self, url: &str, name: &str) -> Option<&str> {
        self.0.iter().find(|c| c.0 == host(url) && c.1 == name).map(|c| c.2.as_str())
    }

    fn take(&mut self, url: &str, headers: &[(String, String)]) {
        for (_, v) in headers.iter().filter(|h| h.0.eq_ignore_ascii_case("set-cookie")) {
            let mut parts = v.split(';');
            let Some((name, value)) = parts.next().and_then(|p| p.split_once('=')) else { continue };
            let (host, name) = (host(url).to_string(), name.trim().to_string());
            self.0.retain(|c| (&c.0, &c.1) != (&host, &name));
            let gone = parts.any(|p| {
                let p = p.trim().to_lowercase();
                p == "max-age=0" || p.starts_with("expires=thu, 01 jan 1970")
            });
            if !gone && !value.trim().is_empty() {
                self.0.push((host, name, value.trim().to_string()));
            }
        }
    }
}

/// The host and port of a URL.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let rest = rest.split(['/', '?', '#']).next().unwrap_or("");
    rest.rsplit_once('@').map_or(rest, |x| x.1)
}

/// A server on this computer. Its certificate is often self-signed.
fn is_local(url: &str) -> bool {
    let h = host(url);
    let name = if h.starts_with('[') { h.split(']').next().unwrap_or(h) } else { h.split(':').next().unwrap_or(h) };
    ["localhost", "127.0.0.1", "0.0.0.0", "[::1"].contains(&name)
        || name.ends_with(".localhost")
        || name.ends_with(".test")
}

pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn send(r: &Request, jar: &mut Jar) -> Result<Answer, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        // A redirect is an answer the person wants to see.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(Duration::from_secs(10)))
        .user_agent(concat!("roundtrip/", env!("CARGO_PKG_VERSION")))
        .tls_config(TlsConfig::builder().disable_verification(is_local(&r.url)).build())
        .build()
        .into();
    let mut headers = r.headers.clone();
    if let Some(c) = jar.header(&r.url).filter(|_| !headers.iter().any(|h| h.0.eq_ignore_ascii_case("cookie"))) {
        headers.push(("Cookie".into(), c));
    }
    macro_rules! with_headers {
        ($b:expr) => {{
            let mut b = $b;
            for (k, v) in &headers {
                b = b.header(k, v);
            }
            b
        }};
    }
    let start = Instant::now();
    let sent = match r.method.as_str() {
        m @ ("POST" | "PUT" | "PATCH") => {
            let b = match m {
                "POST" => agent.post(&r.url),
                "PUT" => agent.put(&r.url),
                _ => agent.patch(&r.url),
            };
            match &r.body {
                Some(body) => with_headers!(b).send(&body[..]),
                None => with_headers!(b).send_empty(),
            }
        }
        m => {
            let b = match m {
                "DELETE" => agent.delete(&r.url),
                "HEAD" => agent.head(&r.url),
                "OPTIONS" => agent.options(&r.url),
                _ => agent.get(&r.url),
            };
            match &r.body {
                Some(body) => with_headers!(b).force_send_body().send(&body[..]),
                None => with_headers!(b).call(),
            }
        }
    };
    let mut res = sent.map_err(|e| explain(e, &r.url))?;
    let head = res.headers().iter();
    let headers: Vec<(String, String)> =
        head.map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).to_string())).collect();
    let mut body = Vec::new();
    let read = res.body_mut().as_reader().take(MAX_BODY + 1).read_to_end(&mut body);
    // An event stream never ends by itself. What came before the timeout is still an answer.
    if let Err(e) = read
        && body.is_empty()
    {
        return Err(format!("The answer broke off: {e}"));
    }
    let cut = body.len() as u64 > MAX_BODY;
    body.truncate(MAX_BODY as usize);
    jar.take(&r.url, &headers);
    Ok(Answer { status: res.status().as_u16(), headers, body, ms: start.elapsed().as_millis() as u64, cut })
}

fn explain(e: ureq::Error, url: &str) -> String {
    let host = host(url);
    match e {
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            let what = if is_local(url) { " Start the dev server, or change the address." } else { "" };
            format!("Nothing answers at {host}.{what}")
        }
        ureq::Error::HostNotFound => format!("There is no server named {host}."),
        ureq::Error::Timeout(_) => format!("{host} did not answer in time."),
        e => format!("{e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_stay_with_their_host_until_they_expire() {
        let mut jar = Jar::default();
        let set = |v: &str| vec![("Set-Cookie".to_string(), v.to_string())];
        jar.take("http://a.test:80/x", &set("s=1; Path=/; HttpOnly"));
        jar.take("http://a.test:80/x", &set("s=2"));
        assert_eq!(jar.header("http://a.test:80/y").as_deref(), Some("s=2"));
        assert_eq!(jar.header("http://b.test/"), None);
        jar.take("http://a.test:80/x", &set("s=; Max-Age=0"));
        assert_eq!(jar.header("http://a.test:80/y"), None);
    }

    #[test]
    fn only_this_computer_skips_the_certificate_check() {
        for u in ["https://localhost:3000/a", "https://app.test", "https://[::1]:8443/", "http://127.0.0.1"] {
            assert!(is_local(u), "{u}");
        }
        for u in ["https://localhost.evil.com", "https://test.com", "https://localhost@evil.com/"] {
            assert!(!is_local(u), "{u}");
        }
    }
}
