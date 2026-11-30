//! Keyboard layouts and variants from the XKB rules list, and Hyprland's comma-joined layout strings.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub layout: String,
    /// Empty for the layout itself.
    pub variant: String,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// Layouts first, each followed by its variants.
    pub entries: Vec<Entry>,
}

impl Catalog {
    pub fn load() -> Catalog {
        let text = std::fs::read_to_string("/usr/share/X11/xkb/rules/evdev.lst")
            .or_else(|_| std::fs::read_to_string("/usr/share/X11/xkb/rules/base.lst"))
            .unwrap_or_default();
        Catalog::parse(&text)
    }

    fn parse(text: &str) -> Catalog {
        let mut layouts: Vec<Entry> = Vec::new();
        let mut variants: Vec<Entry> = Vec::new();
        let mut section = "";
        for line in text.lines() {
            if let Some(s) = line.strip_prefix("! ") {
                section = match s.trim() {
                    "layout" => "layout",
                    "variant" => "variant",
                    _ => "",
                };
                continue;
            }
            let line = line.trim();
            let Some((code, rest)) = line.split_once(char::is_whitespace) else { continue };
            let rest = rest.trim();
            match section {
                "layout" => layouts.push(Entry { layout: code.into(), variant: String::new(), label: rest.into() }),
                "variant" => {
                    if let Some((layout, label)) = rest.split_once(": ") {
                        variants.push(Entry { layout: layout.into(), variant: code.into(), label: label.into() });
                    }
                }
                _ => {}
            }
        }
        layouts.sort_by(|a, b| a.label.cmp(&b.label));
        let mut entries = Vec::with_capacity(layouts.len() + variants.len());
        for l in layouts {
            let code = l.layout.clone();
            entries.push(l);
            entries.extend(variants.iter().filter(|v| v.layout == code).cloned());
        }
        Catalog { entries }
    }

    pub fn label(&self, layout: &str, variant: &str) -> String {
        self.entries
            .iter()
            .find(|e| e.layout == layout && e.variant == variant)
            .map(|e| e.label.clone())
            .unwrap_or_else(|| if variant.is_empty() { layout.to_uppercase() } else { format!("{} ({variant})", layout.to_uppercase()) })
    }
}

/// One active layout with its variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub layout: String,
    pub variant: String,
}

/// Pairs Hyprland's "ee,us" and ",intl" strings. A short variant list means no variant for the rest.
pub fn split(layouts: &str, variants: &str) -> Vec<Layout> {
    let vs: Vec<&str> = variants.split(',').collect();
    layouts
        .split(',')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(i, l)| Layout { layout: l.into(), variant: vs.get(i).map(|v| v.trim().to_string()).unwrap_or_default() })
        .collect()
}

pub fn join(list: &[Layout]) -> (String, String) {
    let l = list.iter().map(|x| x.layout.as_str()).collect::<Vec<_>>().join(",");
    let v = list.iter().map(|x| x.variant.as_str()).collect::<Vec<_>>().join(",");
    // Hyprland takes "" for no variants. ",," is the same but looks odd in the config.
    let v = if v.chars().all(|c| c == ',') { String::new() } else { v };
    (l, v)
}

/// Shortcut choices for switching layouts, as XKB `grp:` options.
pub const SWITCH: [(&str, &str); 5] = [
    ("", "None"),
    ("grp:alt_shift_toggle", "Alt+Shift"),
    ("grp:win_space_toggle", "Super+Space"),
    ("grp:ctrl_shift_toggle", "Ctrl+Shift"),
    ("grp:caps_toggle", "Caps Lock"),
];

/// What Caps Lock does, as XKB options.
pub const CAPS: [(&str, &str); 4] = [("", "Caps Lock"), ("ctrl:nocaps", "Ctrl"), ("caps:escape", "Escape"), ("caps:none", "Nothing")];

/// The Compose key, as XKB options.
pub const COMPOSE: [(&str, &str); 4] =
    [("", "None"), ("compose:ralt", "Right Alt"), ("compose:menu", "Menu"), ("compose:rctrl", "Right Ctrl")];

/// The option from `group` that `options` holds, or "" when none of them.
pub fn pick<'a>(options: &str, group: &[(&'a str, &'a str)]) -> &'a str {
    options.split(',').map(str::trim).find_map(|o| group.iter().find(|(k, _)| !k.is_empty() && *k == o).map(|(k, _)| *k)).unwrap_or("")
}

/// Swaps the option of one group in an options string. Options Tailor does not know stay.
pub fn with_option(options: &str, group: &[(&str, &str)], chosen: &str) -> String {
    let mut v: Vec<String> = options
        .split(',')
        .map(|o| o.trim().to_string())
        .filter(|o| !o.is_empty() && !group.iter().any(|(k, _)| !k.is_empty() && k == o))
        .collect();
    if !chosen.is_empty() {
        v.push(chosen.to_string());
    }
    v.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_rules_list() {
        let text = "! model\n  pc105  Generic\n\n! layout\n  us              English (US)\n  ee              Estonian\n\n\
                    ! variant\n  nodeadkeys      ee: Estonian (no dead keys)\n  intl            us: English (US, intl.)\n\n\
                    ! option\n  grp:alt_shift_toggle Alt+Shift\n";
        let c = Catalog::parse(text);
        let codes: Vec<(&str, &str)> = c.entries.iter().map(|e| (e.layout.as_str(), e.variant.as_str())).collect();
        assert_eq!(codes, [("us", ""), ("us", "intl"), ("ee", ""), ("ee", "nodeadkeys")]);
        assert_eq!(c.label("ee", "nodeadkeys"), "Estonian (no dead keys)");
    }

    #[test]
    fn splits_and_joins_layouts_and_options() {
        let l = split("ee,us", ",intl");
        assert_eq!(l[1], Layout { layout: "us".into(), variant: "intl".into() });
        assert_eq!(join(&l), ("ee,us".into(), ",intl".into()));
        assert_eq!(join(&split("ee,us", "")), ("ee,us".into(), "".into()));
        let o = with_option("grp:alt_shift_toggle,lv3:ralt_switch", &SWITCH, "grp:win_space_toggle");
        assert_eq!(o, "lv3:ralt_switch,grp:win_space_toggle");
        assert_eq!(pick(&o, &SWITCH), "grp:win_space_toggle");
        assert_eq!(pick(&o, &CAPS), "");
    }
}
