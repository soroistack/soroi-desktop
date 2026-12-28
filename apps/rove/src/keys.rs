//! The keys that AI apps can press, as Chromium wants them.

use serde_json::{Value, json};

const ALT: u64 = 1;
const CONTROL: u64 = 2;
const META: u64 = 4;
const SHIFT: u64 = 8;

/// Name, code in Chromium, and the text it types.
const NAMED: [(&str, u32, &str); 14] = [
    ("Enter", 13, "\r"),
    ("Escape", 27, ""),
    ("Tab", 9, ""),
    ("Space", 32, " "),
    ("Backspace", 8, ""),
    ("Delete", 46, ""),
    ("ArrowLeft", 37, ""),
    ("ArrowUp", 38, ""),
    ("ArrowRight", 39, ""),
    ("ArrowDown", 40, ""),
    ("PageUp", 33, ""),
    ("PageDown", 34, ""),
    ("End", 35, ""),
    ("Home", 36, ""),
];

/// From a name like `Escape`, `j` or `Control+k`.
pub fn event(name: &str) -> Result<Value, String> {
    let key = find(name).ok_or(format!("There is no key {name}."))?;
    let held = key["modifiers"].as_u64().unwrap_or_default();
    let is_clipboard = match key["code"].as_str().unwrap_or_default() {
        "KeyC" | "KeyV" | "KeyX" => held & (CONTROL | META) > 0,
        "Delete" => held & SHIFT > 0,
        _ => false,
    };
    // It can hold a password that the person copied.
    if is_clipboard { Err("The clipboard is for the person only. Use type for text.".into()) } else { Ok(key) }
}

fn find(name: &str) -> Option<Value> {
    // The key can be a plus itself.
    let split = name.char_indices().rev().skip(1).find(|(_, c)| *c == '+').map(|(at, _)| at);
    let (held, key) = split.map_or(("", name), |at| (&name[..at], &name[at + 1..]));
    let mut modifiers = 0;
    for held in held.split('+').filter(|held| !held.is_empty()) {
        modifiers |= match held {
            "Alt" => ALT,
            "Control" => CONTROL,
            "Meta" => META,
            "Shift" => SHIFT,
            _ => return None,
        };
    }
    let (key, code, number, text) = if let Some((key, number, text)) = NAMED.iter().find(|(named, ..)| *named == key) {
        (if *key == "Space" { " " } else { key }.to_string(), key.to_string(), *number, text.to_string())
    } else {
        let mut letters = key.chars();
        let letter = letters.next().filter(|_| letters.next().is_none())?;
        let letter = if modifiers & SHIFT > 0 { letter.to_ascii_uppercase() } else { letter };
        let upper = letter.to_ascii_uppercase();
        let (code, number) = match upper {
            'A'..='Z' => (format!("Key{upper}"), upper as u32),
            '0'..='9' => (format!("Digit{upper}"), upper as u32),
            _ => (String::new(), 0),
        };
        (letter.to_string(), code, number, letter.to_string())
    };
    let text = if modifiers & (ALT | CONTROL | META) > 0 { String::new() } else { text };
    Some(json!({ "key": key, "code": code, "windowsVirtualKeyCode": number, "modifiers": modifiers, "text": text }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_key_with_what_is_held() {
        let key = event("Control+Shift+k").unwrap();
        assert_eq!(
            (&key["key"], &key["code"], &key["modifiers"], &key["text"]),
            (&json!("K"), &json!("KeyK"), &json!(10), &json!(""))
        );
        assert_eq!(event("+").unwrap()["text"], "+");
        assert_eq!(event("Control++").unwrap()["key"], "+");
        assert_eq!(event("Space").unwrap()["key"], " ");
        assert!(event("Hyper+k").is_err() && event("Entr").is_err() && event("").is_err());
        assert!(["Control+v", "Control+Shift+V", "Meta+c", "Shift+Delete"].iter().all(|key| event(key).is_err()));
        assert!(event("v").is_ok() && event("Delete").is_ok());
    }
}
