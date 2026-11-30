//! com.canonical.dbusmenu: reads a tray item's menu and sends clicks back.

use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

use crate::model::MenuEntry;

const IFACE: &str = "com.canonical.dbusmenu";

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

pub fn fetch(conn: &Connection, dest: &str, path: &str) -> Option<Vec<MenuEntry>> {
    let p = Proxy::new(conn, dest.to_string(), path.to_string(), IFACE).ok()?;
    // Some apps (Electron) fill the menu only after AboutToShow.
    let _: Result<bool, _> = p.call("AboutToShow", &(0i32,));
    let (_, root): (u32, Layout) = p.call("GetLayout", &(0i32, -1i32, Vec::<&str>::new())).ok()?;
    let mut out = Vec::new();
    walk(&root.2, 0, &mut out);
    // No separator at the ends or two in a row.
    out.dedup_by(|a, b| matches!((a, b), (MenuEntry::Separator, MenuEntry::Separator)));
    while matches!(out.first(), Some(MenuEntry::Separator)) {
        out.remove(0);
    }
    while matches!(out.last(), Some(MenuEntry::Separator)) {
        out.pop();
    }
    Some(out)
}

fn child(v: &OwnedValue) -> Option<Layout> {
    let mut val: Value = v.try_clone().ok()?.into();
    while let Value::Value(inner) = val {
        val = *inner;
    }
    Layout::try_from(val).ok()
}

fn prop_str(props: &HashMap<String, OwnedValue>, k: &str) -> Option<String> {
    props.get(k).and_then(|v| String::try_from(v.try_clone().ok()?).ok())
}

fn prop_bool(props: &HashMap<String, OwnedValue>, k: &str) -> Option<bool> {
    props.get(k).and_then(|v| bool::try_from(v).ok())
}

fn prop_i32(props: &HashMap<String, OwnedValue>, k: &str) -> Option<i32> {
    props.get(k).and_then(|v| i32::try_from(v).ok())
}

/// GTK-style labels mark the access key with `_`. A doubled `__` is a real underscore.
pub fn clean_label(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                chars.next();
                out.push('_');
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn walk(children: &[OwnedValue], depth: u8, out: &mut Vec<MenuEntry>) {
    for c in children {
        let Some((id, props, kids)) = child(c) else { continue };
        if prop_bool(&props, "visible") == Some(false) {
            continue;
        }
        if prop_str(&props, "type").as_deref() == Some("separator") {
            out.push(MenuEntry::Separator);
            continue;
        }
        let label = clean_label(&prop_str(&props, "label").unwrap_or_default());
        let submenu = prop_str(&props, "children-display").as_deref() == Some("submenu") || !kids.is_empty();
        if submenu {
            out.push(MenuEntry::Heading { label, depth });
            walk(&kids, depth.saturating_add(1), out);
            continue;
        }
        let check = match prop_str(&props, "toggle-type").as_deref() {
            Some("checkmark" | "radio") => Some(prop_i32(&props, "toggle-state") == Some(1)),
            _ => None,
        };
        let enabled = prop_bool(&props, "enabled").unwrap_or(true);
        out.push(MenuEntry::Item { id, label, enabled, check, depth });
    }
}

pub fn click(conn: &Connection, dest: &str, path: &str, id: i32) {
    if let Ok(p) = Proxy::new(conn, dest.to_string(), path.to_string(), IFACE) {
        let stamp = 0u32;
        let _: Result<(), _> = p.call("Event", &(id, "clicked", Value::I32(0), stamp));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_drop_access_keys() {
        assert_eq!(clean_label("_Quit"), "Quit");
        assert_eq!(clean_label("snake__case"), "snake_case");
    }
}
