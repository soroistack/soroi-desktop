//! `secret://<vault>/<item>/<field>` references and the `.env` files that hold them.

use zeroize::Zeroizing;

use crate::model::Kind;
use crate::vault::Session;

#[derive(Clone, Debug, PartialEq)]
pub struct Ref {
    pub vault: String,
    pub item: String,
    pub field: Option<String>,
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse(text: &str) -> Option<Ref> {
    let rest = text.trim().strip_prefix("secret://")?;
    let parts: Vec<String> = rest.split('/').map(decode).collect();
    match parts.as_slice() {
        [v, i] if !v.is_empty() && !i.is_empty() => Some(Ref {
            vault: v.clone(),
            item: i.clone(),
            field: None,
        }),
        [v, i, f] if !v.is_empty() && !i.is_empty() => Some(Ref {
            vault: v.clone(),
            item: i.clone(),
            field: (!f.is_empty()).then(|| f.clone()),
        }),
        _ => None,
    }
}

/// `KEY=value` pairs in file order. Handles `export`, quotes, `\n` in double quotes and `#` comments.
pub fn parse_dotenv(text: &str) -> Vec<(String, Zeroizing<String>)> {
    let mut out = vec![];
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let v = v.trim();
        let value = if let Some(inner) = v
            .strip_prefix('"')
            .and_then(|r| r.rfind('"').map(|end| &r[..end]))
        {
            inner.replace("\\n", "\n").replace("\\\"", "\"")
        } else if let Some(inner) = v
            .strip_prefix('\'')
            .and_then(|r| r.rfind('\'').map(|end| &r[..end]))
        {
            inner.to_string()
        } else {
            v.split(" #").next().unwrap_or("").trim().to_string()
        };
        out.push((k.to_string(), Zeroizing::new(value)));
    }
    out
}

pub struct Resolved {
    pub label: String,
    /// One pair for a field. An `env` item gives every variable of its file.
    pub values: Vec<(Option<String>, Zeroizing<String>)>,
}

pub fn resolve(s: &Session, r: &Ref) -> Result<Resolved, String> {
    let vaults: Vec<&String> = s
        .copy
        .vaults
        .iter()
        .map(|v| &v.id)
        .filter(|id| {
            **id == r.vault
                || s.vault_names
                    .get(*id)
                    .is_some_and(|n| n.eq_ignore_ascii_case(&r.vault))
        })
        .collect();
    let vault_id = match vaults.as_slice() {
        [one] => (*one).clone(),
        [] => return Err(format!("No vault named \"{}\"", r.vault)),
        _ => {
            return Err(format!(
                "Two vaults are named \"{}\". Use the vault id",
                r.vault
            ));
        }
    };
    let items: Vec<_> = s
        .entries
        .iter()
        .filter(|e| e.row.vault_id == vault_id && e.row.deleted_at.is_none())
        .filter(|e| e.row.id == r.item || e.data.name.eq_ignore_ascii_case(&r.item))
        .collect();
    let e = match items.as_slice() {
        [one] => *one,
        [] => return Err(format!("No item \"{}\" in vault \"{}\"", r.item, r.vault)),
        _ => {
            return Err(format!(
                "Two items are named \"{}\". Use the item id",
                r.item
            ));
        }
    };
    let is_env = e.data.kind() == Some(Kind::Env);
    let field_id = r.field.clone().unwrap_or_else(|| {
        if is_env {
            "env".into()
        } else {
            "password".into()
        }
    });
    let label = format!(
        "{} / {} / {}",
        s.vault_names.get(&vault_id).cloned().unwrap_or_default(),
        e.data.name,
        field_id
    );
    let field = e.data.field(&field_id);
    let values = match field {
        Some(f) if is_env && f.id == "env" => parse_dotenv(&f.value)
            .into_iter()
            .map(|(k, v)| (Some(k), v))
            .collect(),
        Some(f) if f.kind == "totp" => {
            vec![(
                None,
                Zeroizing::new(
                    crate::totp::current(&f.value)
                        .ok_or("The one-time code secret is not valid")?
                        .0,
                ),
            )]
        }
        Some(f) => vec![(None, Zeroizing::new(f.value.clone()))],
        None if field_id == "username" => vec![(None, Zeroizing::new(e.data.username.clone()))],
        None => return Err(format!("\"{}\" has no field \"{field_id}\"", e.data.name)),
    };
    Ok(Resolved { label, values })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_parse() {
        assert_eq!(
            parse("secret://Personal/GitHub%20work/token"),
            Some(Ref {
                vault: "Personal".into(),
                item: "GitHub work".into(),
                field: Some("token".into())
            })
        );
        assert_eq!(
            parse("secret://P/I"),
            Some(Ref {
                vault: "P".into(),
                item: "I".into(),
                field: None
            })
        );
        assert_eq!(parse("secret://P"), None);
        assert_eq!(parse("https://x/y"), None);
    }

    #[test]
    fn dotenv_parses() {
        let env = parse_dotenv(
            "# c\nexport A=1\nB=\"two\\nlines\"\nC='x # y'\nD=plain # note\nbad line\n",
        );
        let got: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            got,
            vec![
                ("A", "1"),
                ("B", "two\nlines"),
                ("C", "x # y"),
                ("D", "plain")
            ]
        );
    }
}
