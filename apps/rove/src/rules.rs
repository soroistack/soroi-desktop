//! Turns block lists in the Adblock Plus format into the files of the Rove extension.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

/// Chromium allows 1000 regular expressions in one set of rules.
const REGEX_LIMIT: usize = 1000;

/// The hosts a rule names, and the hosts it leaves out.
type Hosts = (Vec<String>, Vec<String>);

const TYPES: [(&str, &str); 14] = [
    ("script", "script"),
    ("image", "image"),
    ("stylesheet", "stylesheet"),
    ("css", "stylesheet"),
    ("font", "font"),
    ("media", "media"),
    ("object", "object"),
    ("subdocument", "sub_frame"),
    ("frame", "sub_frame"),
    ("xmlhttprequest", "xmlhttprequest"),
    ("xhr", "xmlhttprequest"),
    ("websocket", "websocket"),
    ("ping", "ping"),
    ("other", "other"),
];

pub struct Files {
    /// Requests to block, in the format of `declarativeNetRequest`.
    pub rules: String,
    /// What to hide on every site, and what to hide or show on single sites.
    pub sites: String,
}

#[derive(Default)]
struct Sites {
    /// Selectors for one site only.
    hide: BTreeMap<String, BTreeSet<String>>,
    /// Selectors that a site needs to stay visible.
    show: BTreeMap<String, BTreeSet<String>>,
    /// Sites where only the selectors in `hide` are used.
    skip: BTreeSet<String>,
    /// Buttons that answer the cookie banner of a site.
    press: BTreeMap<String, BTreeSet<String>>,
}

pub fn convert(lists: &[String]) -> Files {
    let mut rules = Vec::new();
    // Most rules name only a host. One rule for all of them keeps Chromium fast.
    let mut hosts: BTreeMap<String, (Value, BTreeSet<String>)> = BTreeMap::new();
    let mut everywhere = BTreeSet::new();
    let mut sites = Sites::default();
    let mut regexes = 0;
    for line in lists.iter().flat_map(|l| l.lines()).map(str::trim) {
        if line.is_empty() || line.starts_with(['!', '[']) || add_hiding(line, &mut everywhere, &mut sites) {
            continue;
        }
        let Some(mut rule) = request_rule(line, &mut sites) else { continue };
        if rule["condition"].get("regexFilter").is_some() {
            regexes += 1;
            if regexes > REGEX_LIMIT {
                continue;
            }
        }
        match only_host(&rule) {
            Some(host) => {
                rule["condition"].as_object_mut().expect("a condition is an object").remove("urlFilter");
                hosts.entry(rule.to_string()).or_insert_with(|| (rule, BTreeSet::new())).1.insert(host);
            }
            None => rules.push(rule),
        }
    }
    for (_, (mut rule, names)) in hosts {
        rule["condition"]["requestDomains"] = json!(names);
        rules.push(rule);
    }
    for (at, rule) in rules.iter_mut().enumerate() {
        rule["id"] = json!(at + 1);
    }
    // A page gets only the selectors with a class or an id that it has, and the few without one.
    let mut keyed: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut rest = Vec::new();
    for selector in &everywhere {
        match key(selector) {
            Some(key) => keyed.entry(key).or_default().push(selector),
            None => rest.push(selector),
        }
    }
    let sites = json!({ "hide": sites.hide, "show": sites.show, "skip": sites.skip, "press": sites.press, "keyed": keyed, "rest": rest });
    Files { rules: Value::from(rules).to_string(), sites: sites.to_string() }
}

/// The class or id that a page must have for this selector: `.ad` for `div.ad > a`.
fn key(selector: &str) -> Option<&str> {
    let name = selector.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
    let rest = name.strip_prefix(['.', '#']).filter(|_| !selector.contains(','))?;
    let end = rest.find(|c: char| c.is_ascii() && !c.is_ascii_alphanumeric() && c != '-' && c != '_');
    let key = &name[..end.map_or(name.len(), |end| end + 1)];
    (key.len() > 1).then_some(key)
}

/// Reads a hiding rule like `shop.ee##.ad`. False: the line is no hiding rule.
fn add_hiding(line: &str, everywhere: &mut BTreeSet<String>, sites: &mut Sites) -> bool {
    let Some(at) = line.find('#') else { return false };
    let (names, rest) = line.split_at(at);
    let (selector, show) = match (rest.strip_prefix("##"), rest.strip_prefix("#@#")) {
        (Some(s), _) => (s, false),
        (_, Some(s)) => (s, true),
        // Other kinds need scripts in the page.
        _ => return ["#?#", "#$#", "#@?#", "#@$#", "#%#"].iter().any(|kind| rest.starts_with(kind)),
    };
    if let Some(button) = button(selector).filter(|_| !show) {
        for name in names.split(',').filter(|n| !n.is_empty() && !n.contains(['*', '~'])) {
            sites.press.entry(name.into()).or_default().insert(button.into());
        }
        return true;
    }
    let known =
        !selector.starts_with(['+', '^']) && !selector.contains(['{', '}', '\\']) && !selector.contains(":-abp-");
    if !known {
        return true;
    }
    if names.is_empty() {
        everywhere.insert(selector.into());
        return true;
    }
    for name in names.split(',').filter(|n| !n.contains('*')) {
        // `~shop.ee##.ad` hides everywhere but on that site.
        let (list, name) = match name.strip_prefix('~') {
            Some(name) if !show => (&mut sites.show, name),
            Some(_) => continue,
            None if show => (&mut sites.show, name),
            None => (&mut sites.hide, name),
        };
        list.entry(name.into()).or_default().insert(selector.into());
    }
    if !show && names.split(',').all(|n| n.starts_with('~')) {
        everywhere.insert(selector.into());
    }
    true
}

/// The button of a uBlock rule: `.no` for `+js(trusted-click-element, .no, , 1000)`.
/// A rule with several buttons has `\,` between them. It is left out.
fn button(selector: &str) -> Option<&str> {
    let options = selector.strip_prefix("+js(trusted-click-element,")?.strip_suffix(')')?;
    let button = options.split(',').next()?.trim();
    (!button.is_empty() && !button.contains('\\')).then_some(button)
}

fn request_rule(line: &str, sites: &mut Sites) -> Option<Value> {
    let (line, allow) = line.strip_prefix("@@").map_or((line, false), |rest| (rest, true));
    let (pattern, options) = match line.rfind('$') {
        Some(at) if is_options(&line[at + 1..]) => (&line[..at], &line[at + 1..]),
        _ => (line, ""),
    };
    let mut condition = Map::new();
    let (mut types, mut not_types) = (BTreeSet::new(), BTreeSet::new());
    let (mut important, mut document) = (false, false);
    for option in options.split(',').filter(|o| !o.is_empty()) {
        let (name, value) = option.split_once('=').unwrap_or((option, ""));
        let (name, not) = name.strip_prefix('~').map_or((name, false), |name| (name, true));
        match name {
            "third-party" | "3p" => drop(condition.insert("domainType".into(), party(!not))),
            "first-party" | "1p" => drop(condition.insert("domainType".into(), party(not))),
            "domain" | "from" => add_hosts(&mut condition, split_hosts(value), "initiatorDomains")?,
            "to" => add_hosts(&mut condition, split_hosts(value), "requestDomains")?,
            "denyallow" => add_hosts(&mut condition, (Vec::new(), split_hosts(value).0), "requestDomains")?,
            "match-case" => drop(condition.insert("isUrlFilterCaseSensitive".into(), json!(true))),
            "important" => important = true,
            "document" | "doc" if allow => document = true,
            "elemhide" | "ehide" | "generichide" | "ghide" if allow => {
                sites.skip.extend(host_of(pattern));
                return None;
            }
            "all" => types.extend(TYPES.map(|(_, kind)| kind)),
            _ => {
                let (_, kind) = TYPES.iter().find(|(key, _)| *key == name)?;
                if not {
                    not_types.insert(*kind)
                } else {
                    types.insert(*kind)
                };
            }
        }
    }
    if document {
        types = BTreeSet::from(["main_frame", "sub_frame"]);
    }
    if !types.is_empty() {
        condition.insert("resourceTypes".into(), json!(types));
    } else if !not_types.is_empty() {
        not_types.insert("main_frame");
        condition.insert("excludedResourceTypes".into(), json!(not_types));
    }
    add_pattern(&mut condition, pattern)?;
    let action = match (allow, document) {
        (true, true) => "allowAllRequests",
        (true, false) => "allow",
        _ => "block",
    };
    let priority = if important { 3 } else { 1 + i32::from(allow) };
    Some(json!({ "priority": priority, "action": { "type": action }, "condition": condition }))
}

/// Tells the options of a rule from a `$` in its URL.
fn is_options(text: &str) -> bool {
    !text.is_empty()
        && text.split(',').all(|o| {
            let name = o.split('=').next().unwrap_or_default().trim_start_matches('~');
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn party(third: bool) -> Value {
    json!(if third { "thirdParty" } else { "firstParty" })
}

/// Chromium has no wildcard for hosts, so `shop.*` is left out.
fn split_hosts(value: &str) -> Hosts {
    let names = value.split('|').filter(|n| !n.contains(['*', '/']) && n.is_ascii());
    let (not, only): (Vec<&str>, Vec<&str>) = names.partition(|n| n.starts_with('~'));
    (
        only.into_iter().map(str::to_ascii_lowercase).collect(),
        not.into_iter().map(|n| n[1..].to_ascii_lowercase()).collect(),
    )
}

/// `None` when no usable host is left: without its hosts the rule would work on every site.
fn add_hosts(condition: &mut Map<String, Value>, (only, not): Hosts, key: &str) -> Option<()> {
    if only.is_empty() && not.is_empty() {
        return None;
    }
    if !only.is_empty() {
        condition.insert(key.into(), json!(only));
    }
    if !not.is_empty() {
        let excluded = format!("excluded{}{}", key[..1].to_uppercase(), &key[1..]);
        condition.insert(excluded, json!(not));
    }
    Some(())
}

fn add_pattern(condition: &mut Map<String, Value>, pattern: &str) -> Option<()> {
    if !pattern.is_ascii() || pattern.contains(' ') || pattern.starts_with("||*") {
        return None;
    }
    if let Some(regex) = pattern.strip_prefix('/').and_then(|p| p.strip_suffix('/')).filter(|p| !p.is_empty()) {
        // Chromium's regular expressions cannot look around or refer back.
        let known = !["(?=", "(?!", "(?<", "\\1", "\\2"].iter().any(|part| regex.contains(part));
        condition.insert("regexFilter".into(), json!(regex));
        return known.then_some(());
    }
    let pattern = pattern.trim_matches('*');
    if !pattern.is_empty() {
        condition.insert("urlFilter".into(), json!(pattern));
    } else if !["initiatorDomains", "requestDomains"].iter().any(|key| condition.contains_key(*key)) {
        return None;
    }
    Some(())
}

/// The host of a rule that names nothing else in the URL.
fn only_host(rule: &Value) -> Option<String> {
    if rule["condition"].get("requestDomains").is_some() || rule["condition"].get("isUrlFilterCaseSensitive").is_some()
    {
        return None;
    }
    let pattern = rule["condition"]["urlFilter"].as_str()?;
    pattern.strip_suffix('^').and_then(host_of)
}

fn host_of(pattern: &str) -> Option<String> {
    let host = pattern.strip_prefix("||")?.trim_end_matches(['^', '/']);
    let plain = host.contains('.') && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    plain.then(|| host.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "[Adblock Plus 2.0]
! comment
||ads.example^
||more.example^
||track.example^$third-party
||shop.ee/banner$image,domain=a.ee|~b.a.ee
@@||ads.example/ok.js$script
@@||bank.ee^$document
@@||news.ee^$generichide
/ads/acctid=
||popup.example^$popup
||wild.example^$domain=shop.*
##.ad-box
##.promo
##div#top-ad[style] > a
##[data-ad]
##.ad, .side
news.ee,~blog.news.ee##.side
shop.ee#@#.promo
err.ee#?#div:-abp-has(.x)
phone.ee,www.phone.*##+js(trusted-click-element, cds-button.no, , 1000)
phone.ee##+js(trusted-click-element, .a\\, .b)
phone.ee##+js(set-cookie, seen, 1)";

    fn rules(list: &str) -> Vec<Value> {
        serde_json::from_str(&convert(&[list.into()]).rules).unwrap()
    }

    #[test]
    fn request_rules() {
        let rules = rules(LIST);
        assert_eq!(rules.len(), 6);
        let find = |text: &str| rules.iter().find(|r| r.to_string().contains(text)).unwrap();
        assert_eq!(find("more.example")["condition"], json!({ "requestDomains": ["ads.example", "more.example"] }));
        assert_eq!(find("track.example")["condition"]["domainType"], "thirdParty");
        let banner = &find("shop.ee/banner")["condition"];
        assert_eq!(banner["initiatorDomains"], json!(["a.ee"]));
        assert_eq!(banner["excludedInitiatorDomains"], json!(["b.a.ee"]));
        assert_eq!(banner["resourceTypes"], json!(["image"]));
        assert!(find("ok.js")["priority"].as_i64() > find("more.example")["priority"].as_i64());
        assert_eq!(find("bank.ee")["action"]["type"], "allowAllRequests");
    }

    #[test]
    fn hiding_rules() {
        let files = convert(&[LIST.into()]);
        let sites: Value = serde_json::from_str(&files.sites).unwrap();
        let keyed = json!({ ".ad-box": [".ad-box"], ".promo": [".promo"], "#top-ad": ["div#top-ad[style] > a"] });
        assert_eq!(sites["keyed"], keyed);
        assert_eq!(sites["rest"], json!([".ad, .side", "[data-ad]"]));
        assert_eq!(sites["show"], json!({ "blog.news.ee": [".side"], "shop.ee": [".promo"] }));
        assert_eq!(sites["hide"], json!({ "news.ee": [".side"] }));
        assert_eq!(sites["skip"], json!(["news.ee"]));
        assert_eq!(sites["press"], json!({ "phone.ee": ["cds-button.no"] }));
    }
}
