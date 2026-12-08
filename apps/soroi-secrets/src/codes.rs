//! Adds 2FA codes from QR codes on screen: one setup code into the item being edited, or a
//! Google Authenticator export into the vault. Matching follows the web app
//! (`apps/secrets/src/features/otp/match-items.ts`).

use crate::model::{Field, ItemData, Kind};
use crate::totp::{self, Imported};
use crate::vault::Session;

/// What a scan found for one field.
pub enum Scan {
    Code(String),
    Many(usize),
    Nothing,
}

/// The first usable 2FA code among the QR codes found.
pub fn one_code(texts: &[String]) -> Scan {
    let mut many = 0;
    for text in texts {
        if text.starts_with("otpauth://") && totp::valid(text) {
            return Scan::Code(text.clone());
        }
        if let Some((codes, _)) = totp::parse_migration(text) {
            match codes.len() {
                1 => return Scan::Code(codes[0].link.clone()),
                0 => {}
                n => many = n,
            }
        }
    }
    if many > 0 {
        Scan::Many(many)
    } else {
        Scan::Nothing
    }
}

/// Every 2FA code in the QR codes found, and the number of entries skipped.
pub fn all_codes(texts: &[String]) -> (Vec<Imported>, usize) {
    let (mut out, mut skipped) = (vec![], 0);
    for text in texts {
        if let Some((codes, s)) = totp::parse_migration(text) {
            out.extend(codes);
            skipped += s;
        } else if text.starts_with("otpauth://") && totp::valid(text) {
            out.push(Imported {
                link: text.clone(),
                issuer: String::new(),
                account: String::new(),
            });
        }
    }
    (out, skipped)
}

fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn site_name(url: &str) -> Option<String> {
    let host = crate::model::origin(url)?;
    let host = host.split("://").nth(1)?.split(':').next()?.to_string();
    let parts: Vec<&str> = host.split('.').collect();
    (parts.len() >= 2).then(|| squash(parts[parts.len() - 2]))
}

/// The login item a code belongs to: the issuer names the item or its site, and the account
/// matches the username when both are set. Items with a code come last.
pub fn match_item<'a>(
    code: &Imported,
    items: impl Iterator<Item = (&'a str, &'a ItemData)>,
) -> Option<&'a str> {
    let issuer = squash(&code.issuer);
    if issuer.is_empty() {
        return None;
    }
    let account = code.account.trim().to_lowercase();
    items
        .filter(|(_, d)| d.kind() == Some(Kind::Login))
        .filter_map(|(id, d)| {
            let name = squash(&d.name);
            let named = (!name.is_empty() && (name.contains(&issuer) || issuer.contains(&name)))
                || d.urls
                    .iter()
                    .any(|u| site_name(u).as_deref() == Some(issuer.as_str()));
            let user = d.username.trim().to_lowercase();
            if !named || (!account.is_empty() && !user.is_empty() && account != user) {
                return None;
            }
            let score =
                1 + if !account.is_empty() && user == account {
                    2
                } else {
                    0
                } + if d.totp().is_none() { 1 } else { 0 };
            Some((score, id))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, id)| id)
}

pub fn with_code(d: &ItemData, link: &str) -> ItemData {
    let mut next = d.clone();
    next.fields.retain(|f| f.kind != "totp");
    next.fields
        .push(Field::new("totp", "One-time code", "totp", link));
    next
}

fn new_item(code: &Imported) -> ItemData {
    let mut d = ItemData::new(Kind::Login);
    d.name = [&code.issuer, &code.account]
        .into_iter()
        .find(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| "2FA code".into());
    d.username = code.account.clone();
    d.fields.retain(|f| f.id != "password");
    d.fields
        .push(Field::new("totp", "One-time code", "totp", &code.link));
    d
}

pub struct Report {
    pub merged: usize,
    pub created: usize,
    pub known: usize,
    pub skipped: usize,
}

/// Puts each code on its matching item in the personal vault, or on a new login item.
pub fn import(s: &mut Session, codes: Vec<Imported>, skipped: usize) -> Result<Report, String> {
    let mut r = Report {
        merged: 0,
        created: 0,
        known: 0,
        skipped,
    };
    let mut used: Vec<String> = vec![];
    for code in codes {
        let live = || s.entries.iter().filter(|e| e.row.deleted_at.is_none());
        if live().any(|e| e.data.totp().is_some_and(|v| totp::same_key(v, &code.link))) {
            r.known += 1;
            continue;
        }
        let editable = live().filter(|e| s.can_edit(&e.row.vault_id) && !used.contains(&e.row.id));
        let target =
            match_item(&code, editable.map(|e| (e.row.id.as_str(), &e.data))).map(String::from);
        match target {
            Some(id) => {
                let data = with_code(&s.entry(&id).ok_or("The item is gone")?.data, &code.link);
                s.update(&id, data)?;
                used.push(id);
                r.merged += 1;
            }
            None => {
                s.add(None, new_item(&code))?;
                r.created += 1;
            }
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(name: &str, user: &str, urls: &[&str], code: bool) -> ItemData {
        let mut d = ItemData::new(Kind::Login);
        d.name = name.into();
        d.username = user.into();
        d.urls = urls.iter().map(|u| u.to_string()).collect();
        if code {
            d.fields
                .push(Field::new("totp", "Code", "totp", "JBSWY3DPEHPK3PXP"));
        }
        d
    }

    fn code(issuer: &str, account: &str) -> Imported {
        Imported {
            link: String::new(),
            issuer: issuer.into(),
            account: account.into(),
        }
    }

    #[test]
    fn matches_like_the_web_app() {
        let items = [
            ("a", login("GitHub work", "work", &[], false)),
            (
                "b",
                login("Code", "kaarel", &["https://github.com/login"], false),
            ),
            ("c", login("GitLab", "kaarel", &[], false)),
            ("d", login("Example", "", &[], true)),
            ("e", login("Example", "", &[], false)),
        ];
        let m =
            |c: Imported| match_item(&c, items.iter().map(|(id, d)| (*id, d))).map(String::from);
        assert_eq!(m(code("GitHub", "kaarel")).as_deref(), Some("b"));
        assert_eq!(m(code("GitHub", "work")).as_deref(), Some("a"));
        assert_eq!(m(code("Discord", "kaarel")), None);
        assert_eq!(m(code("", "kaarel")), None);
        assert_eq!(m(code("Example", "")).as_deref(), Some("e"));
    }

    #[test]
    fn one_code_from_scans() {
        let link = "otpauth://totp/A:a?secret=JBSWY3DPEHPK3PXP".to_string();
        assert!(matches!(one_code(&["hello".into(), link.clone()]), Scan::Code(c) if c == link));
        assert!(matches!(one_code(&["hello".into()]), Scan::Nothing));
    }

    fn render(text: &str) -> crate::qr::Gray {
        let code = qrcode::QrCode::new(text.as_bytes()).unwrap();
        let (n, scale, quiet) = (code.width(), 4, 4);
        let side = (n + 2 * quiet) * scale;
        let mut pixels = vec![255u8; side * side];
        for y in 0..n * scale {
            for x in 0..n * scale {
                if code[(x / scale, y / scale)] == qrcode::Color::Dark {
                    pixels[(y + quiet * scale) * side + x + quiet * scale] = 0;
                }
            }
        }
        crate::qr::Gray {
            width: side,
            height: side,
            pixels,
        }
    }

    fn field(n: u8, b: &[u8]) -> Vec<u8> {
        let mut v = vec![n << 3 | 2, b.len() as u8];
        v.extend_from_slice(b);
        v
    }

    // A Google Authenticator export QR code on screen goes into the vault: the GitHub code
    // onto the GitHub login, the other as a new item. A second scan adds nothing.
    #[test]
    fn imports_an_export_qr_code() {
        let mut gh = field(1, b"12345678901234567890");
        gh.extend(field(2, b"kaarel"));
        gh.extend(field(3, b"GitHub"));
        gh.extend([6 << 3, 2]);
        let mut ex = field(1, b"abcdefghij0123456789");
        ex.extend(field(2, b"Example:me@example.com"));
        ex.extend([6 << 3, 2]);
        let mut payload = field(1, &gh);
        payload.extend(field(1, &ex));
        let data = data_encoding::BASE64
            .encode(&payload)
            .replace('+', "%2B")
            .replace('/', "%2F")
            .replace('=', "%3D");
        let texts = crate::qr::decode(&render(&format!("otpauth-migration://offline?data={data}")));

        let (mut s, _) = Session::create(
            crate::vault::tests::temp_store("codes"),
            "correct horse battery",
            None,
        )
        .unwrap();
        let mut d = ItemData::new(Kind::Login);
        d.name = "GitHub".into();
        d.urls = vec!["https://github.com".into()];
        d.username = "kaarel".into();
        d.fields[0].value = "pw".into();
        let id = s.add(None, d).unwrap();

        let (codes, skipped) = all_codes(&texts);
        let r = import(&mut s, codes, skipped).unwrap();
        assert_eq!((r.merged, r.created, r.known), (1, 1, 0));
        let gh = s.entry(&id).unwrap();
        assert_eq!(gh.data.password(), Some("pw"));
        let link = gh.data.totp().unwrap().to_string();
        assert_eq!(
            crate::requests::step_value(&gh.data, "code").unwrap().len(),
            6
        );
        assert!(totp::same_key(&link, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"));
        let ex = s.entries.iter().find(|e| e.data.name == "Example").unwrap();
        assert_eq!(ex.data.username, "me@example.com");

        let (codes, skipped) = all_codes(&texts);
        let again = import(&mut s, codes, skipped).unwrap();
        assert_eq!((again.merged, again.created, again.known), (0, 0, 2));
    }
}
