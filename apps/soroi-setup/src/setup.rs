//! The setup run: pick apps and a theme, show the plan, then install, write Hyprland config and set the theme.

use std::path::{Path, PathBuf};

use crate::Options;
use crate::catalog::{self, APPS, App, THEMES};
use crate::{hypr, packages, term, theme};

fn tilde(p: &Path) -> String {
    match dirs::home_dir().and_then(|h| p.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    }
}

fn names(apps: &[&App]) -> String {
    apps.iter().map(|a| a.name).collect::<Vec<_>>().join(", ")
}

pub fn list() {
    for app in APPS {
        let state = if packages::installed(app.name) { term::green("installed") } else { term::dim("not installed") };
        let pkg = if app.aur { app.package() } else { "no AUR package yet".into() };
        println!("{:<12} {:<44} {state}", term::bold(app.name), app.about);
        println!("{:<12} {}", "", term::dim(&pkg));
        for &item in app.hypr {
            println!("{:<12} {}", "", term::dim(&format!("Hyprland: {}", hypr::describe(item))));
        }
    }
}

pub fn remove_hypr() -> Result<(), String> {
    let dir = hypr::dir().ok_or("cannot find the config folder")?;
    let done = hypr::remove(&dir)?;
    if done.is_empty() {
        println!("No Soroi Hyprland config to remove.");
    }
    for d in done {
        println!("{} {d}", term::green("done"));
    }
    Ok(())
}

/// Parses "1 3 beacon" or "all". Err names the part it cannot read.
fn parse_pick(input: &str) -> Result<Vec<&'static App>, String> {
    let input = input.trim();
    if input.is_empty() || input.eq_ignore_ascii_case("all") {
        return Ok(APPS.iter().collect());
    }
    let mut out: Vec<&'static App> = Vec::new();
    for part in input.split([',', ' ']).filter(|p| !p.is_empty()) {
        let app = match part.parse::<usize>() {
            Ok(n) if (1..=APPS.len()).contains(&n) => &APPS[n - 1],
            _ => catalog::find(part).ok_or(format!("no app {part}"))?,
        };
        if !out.iter().any(|a| a.name == app.name) {
            out.push(app);
        }
    }
    Ok(out)
}

fn pick_apps() -> Vec<&'static App> {
    println!("{}", term::bold("Apps"));
    for (i, app) in APPS.iter().enumerate() {
        let state = if packages::installed(app.name) { term::green("installed") } else { String::new() };
        println!("  {:>2}  {:<12} {:<44} {state}", i + 1, app.label, term::dim(app.about));
    }
    loop {
        match parse_pick(&term::ask("Apps to set up (numbers or names, Enter for all): ")) {
            Ok(apps) => return apps,
            Err(e) => println!("{}", term::yellow(&e)),
        }
    }
}

fn pick_theme() -> Option<&'static str> {
    println!("\n{}", term::bold("Theme"));
    println!("   0  Keep each app's theme");
    for (i, (_, label)) in THEMES.iter().enumerate() {
        println!("  {:>2}  {label}", i + 1);
    }
    loop {
        let a = term::ask("Theme [1]: ");
        if a.is_empty() {
            return Some(THEMES[0].0);
        }
        match a.parse::<usize>() {
            Ok(0) => return None,
            Ok(n) if n <= THEMES.len() => return Some(THEMES[n - 1].0),
            _ => {}
        }
        if let Some(k) = catalog::theme_key(&a) {
            return Some(k);
        }
        println!("{}", term::yellow(&format!("no theme {a}")));
    }
}

#[derive(Default)]
struct Install {
    aur: Vec<String>,
    source: Vec<&'static App>,
    /// Apps setup cannot install, with the reason.
    missing: Vec<(&'static App, &'static str)>,
}

fn plan_install(o: &Options, apps: &[&'static App], source: Option<&Path>) -> Install {
    let mut ins = Install::default();
    if o.no_install {
        return ins;
    }
    let wanted: Vec<&'static App> =
        apps.iter().copied().filter(|a| o.reinstall || !packages::installed(a.name)).collect();
    if source.is_some() {
        ins.source = wanted;
        return ins;
    }
    let mut ask = Vec::new();
    for app in wanted {
        if app.aur {
            ask.push(app);
        } else {
            ins.missing.push((app, "no AUR package yet"));
        }
    }
    let pkgs: Vec<String> = ask.iter().map(|a| a.package()).collect();
    match packages::on_aur(&pkgs) {
        Ok(found) => {
            for app in ask {
                if found.contains(&app.package()) {
                    ins.aur.push(app.package());
                } else {
                    ins.missing.push((app, "not on the AUR yet"));
                }
            }
        }
        Err(e) => {
            println!("{}", term::yellow(&format!("Cannot reach the AUR ({e}). The AUR helper checks the names.")));
            ins.aur = pkgs;
        }
    }
    ins
}

pub fn run(mut o: Options) -> Result<(), String> {
    let ask = term::interactive() && !o.yes;
    let apps = match o.apps.take() {
        Some(a) => a,
        None if ask => pick_apps(),
        None => return Err("pick the apps with --apps or --all".into()),
    };
    if apps.is_empty() {
        return Err("no apps picked".into());
    }
    let theme_key = match o.theme {
        _ if o.no_theme => None,
        Some(t) => t,
        None if ask => pick_theme(),
        None => None,
    };
    let source = o.source.as_deref().map(packages::check_source).transpose()?;

    let ins = plan_install(&o, &apps, source.as_deref());
    // Apps that are there after the install step. Hyprland lines and themes are only for them.
    let present: Vec<&'static App> = apps
        .iter()
        .copied()
        .filter(|a| packages::installed(a.name) || !ins.missing.iter().any(|(m, _)| m.name == a.name))
        .collect();
    let hypr_dir = hypr::dir().ok_or("cannot find the config folder")?;
    let hplan = (!o.no_hypr).then(|| hypr::plan(&present, &hypr::existing(&hypr_dir)));
    let themed: Vec<(&'static App, PathBuf)> = match theme_key {
        Some(k) => present
            .iter()
            .filter_map(|a| theme::settings_path(a.name).map(|p| (*a, p)))
            .filter(|(_, p)| theme::current(p).as_deref() != Some(k))
            .collect(),
        None => Vec::new(),
    };
    let helper = packages::helper();

    println!("\n{}", term::bold("Plan"));
    let pad = " ".repeat(12);
    if !ins.aur.is_empty() {
        let via = helper.map_or(term::red("needs paru or yay"), |h| format!("with {h}"));
        println!("  Install   {} {}", ins.aur.join(" "), term::dim(&via));
    }
    if !ins.source.is_empty() {
        let dir = source.as_deref().map(tilde).unwrap_or_default();
        println!("  Build     {} {}", names(&ins.source), term::dim(&format!("from {dir}")));
    }
    for (app, why) in &ins.missing {
        let hint = if packages::installed(app.name) { "" } else { ". Use --source <soroi-desktop checkout>" };
        println!("  {} {}: {why}{hint}", term::yellow("Skip     "), app.package());
    }
    if let Some(p) = &hplan {
        println!("  Hyprland  {}", tilde(&hypr_dir.join(hypr::FILE)));
        for (_, item) in &p.keep {
            println!("{pad}{} {}", term::green("+"), hypr::describe(*item));
        }
        for (_, item, why) in &p.skip {
            println!(
                "{pad}{} {} {}",
                term::dim("-"),
                term::dim(&hypr::describe(*item)),
                term::dim(&format!("({why})"))
            );
        }
    }
    if let Some(k) = theme_key {
        let apps: Vec<&App> = themed.iter().map(|(a, _)| *a).collect();
        if apps.is_empty() {
            println!("  Theme     {k} {}", term::dim("(every app has it already)"));
        } else {
            println!("  Theme     {k} in {}", names(&apps));
        }
    }

    if o.dry_run {
        if let Some(p) = &hplan {
            println!("\n{}\n{}", term::bold(&tilde(&hypr_dir.join(hypr::FILE))), hypr::render(p));
        }
        print_notes(&present);
        println!("\n{}", term::yellow("Dry run: nothing changed. Run the same command without --dry-run to apply it."));
        return Ok(());
    }
    let work = !ins.aur.is_empty() || !ins.source.is_empty() || hplan.is_some() || !themed.is_empty();
    if !work {
        println!("\nNothing to do.");
        return Ok(());
    }
    if ask && !term::confirm("\nApply this plan?") {
        println!("Stopped. Nothing changed.");
        return Ok(());
    }

    if !ins.aur.is_empty() {
        let h = helper.ok_or("installing from the AUR needs paru or yay. Install one, or pass --source <checkout>.")?;
        println!("\n{}", term::bold("Installing"));
        packages::install_aur(h, &ins.aur, o.yes, o.reinstall)?;
    }
    if let (Some(dir), false) = (&source, ins.source.is_empty()) {
        println!("\n{}", term::bold("Building"));
        packages::install_source(dir, &ins.source)?;
    }
    let mut failed = false;
    if let Some(p) = &hplan {
        println!("\n{}", term::bold("Hyprland"));
        match hypr::write(&hypr_dir, p) {
            Ok(done) => {
                for d in done.iter().chain(hypr::start_now(p).iter()) {
                    println!("  {} {d}", term::green("done"));
                }
            }
            Err(e) => {
                failed = true;
                println!("  {} {e}", term::red("failed"));
            }
        }
    }
    if !themed.is_empty() {
        println!("\n{}", term::bold("Theme"));
        for (app, path) in &themed {
            match theme::set(path, theme_key.unwrap_or("system")) {
                Ok(_) => println!("  {} {} in {}", term::green("done"), app.name, tilde(path)),
                Err(e) => {
                    failed = true;
                    println!("  {} {e}", term::red("failed"));
                }
            }
        }
        println!("  {}", term::dim("Open apps pick up the theme when they start again."));
    }
    print_notes(&present);
    if failed { Err("some steps failed, see above".into()) } else { Ok(()) }
}

fn print_notes(apps: &[&App]) {
    let notes: Vec<&str> = apps.iter().filter_map(|a| a.note).collect();
    if !notes.is_empty() {
        println!("\n{}", term::bold("By hand"));
        for n in notes {
            println!("  {n}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_picks() {
        assert_eq!(parse_pick("").unwrap().len(), APPS.len());
        let p = parse_pick("1, beacon 1 Latch").unwrap();
        let n: Vec<&str> = p.iter().map(|a| a.name).collect();
        assert_eq!(n, ["lookout", "beacon", "latch"]);
        assert!(parse_pick("99").is_err());
    }
}
