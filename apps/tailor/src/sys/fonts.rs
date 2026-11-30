//! Installed font families from fontconfig, and "Family Size" strings as GTK writes them.

use std::collections::BTreeMap;

use super::run;

#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    pub name: String,
    pub mono: bool,
}

/// One family per line: the first name, a tab, then the spacing (100 mono, 90 dual width, empty proportional).
pub fn families() -> Vec<Family> {
    let out = run("fc-list", &["--format", "%{family[0]}\t%{spacing}\n"]).unwrap_or_default();
    parse(&out)
}

fn parse(out: &str) -> Vec<Family> {
    let mut map: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for line in out.lines() {
        let (name, spacing) = line.split_once('\t').unwrap_or((line, ""));
        let name = name.trim();
        if name.is_empty() || name.starts_with('.') {
            continue;
        }
        let mono = spacing.trim().parse::<u32>().is_ok_and(|s| s >= 90);
        let e = map.entry(name.to_lowercase()).or_insert((name.to_string(), mono));
        e.1 |= mono;
    }
    map.into_values().map(|(name, mono)| Family { name, mono }).collect()
}

/// Splits "Cantarell Bold 11" into ("Cantarell Bold", 11).
pub fn split(spec: &str) -> (String, f32) {
    let spec = spec.trim();
    match spec.rsplit_once(' ') {
        Some((f, s)) if s.parse::<f32>().is_ok() => (f.trim().to_string(), s.parse().unwrap_or(11.0)),
        _ => (spec.to_string(), 11.0),
    }
}

pub fn join(family: &str, size: f32) -> String {
    if size.fract() == 0.0 { format!("{family} {size:.0}") } else { format!("{family} {size}") }
}

/// The font file fontconfig picks for a family, for the preview.
pub fn file(family: &str) -> Option<String> {
    let f = run("fc-match", &["--format", "%{file}", family]).ok()?;
    let ok = f.ends_with(".ttf") || f.ends_with(".otf") || f.ends_with(".TTF") || f.ends_with(".OTF");
    ok.then_some(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_families_and_specs() {
        let out = "Cantarell\t\nJetBrains Mono\t100\nJetBrains Mono\t\n.hidden\t\nNoto Sans Mono\t90\n";
        let f = parse(out);
        let names: Vec<(&str, bool)> = f.iter().map(|f| (f.name.as_str(), f.mono)).collect();
        assert_eq!(names, [("Cantarell", false), ("JetBrains Mono", true), ("Noto Sans Mono", true)]);
        assert_eq!(split("Adwaita Sans 12"), ("Adwaita Sans".into(), 12.0));
        assert_eq!(split("Inter"), ("Inter".into(), 11.0));
        assert_eq!(join("Inter", 10.5), "Inter 10.5");
    }
}
