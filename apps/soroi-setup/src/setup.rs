//! The setup run: pick the desktop, apps and theme, show the plan, then install, write the desktop
//! config and set the theme.

use std::path::{Path, PathBuf};

use crate::Options;
use crate::catalog::{self, APPS, App, THEMES};
use crate::desktop::{self, Desktop, Env, tilde};
use crate::{packages, term, theme};

fn names(apps: &[&App]) -> String {
    apps.iter().map(|a| a.name).collect::<Vec<_>>().join(", ")
}

pub fn list() {
    for app in APPS {
        let state = if packages::installed(app.name) { term::green("installed") } else { term::dim("not installed") };
        let pkg = match (app.packaged, packages::apt()) {
            (false, _) => "no package yet".into(),
            (true, true) => app.deb_package(),
            (true, false) => app.package(),
        };
        println!("{:<12} {:<44} {state}", term::bold(app.name), app.about);
        let runs = desktop::needs(app.runs);
        println!("{:<12} {}", "", term::dim(&if runs.is_empty() { pkg } else { format!("{pkg}, {runs}") }));
        for &item in app.wire {
            println!("{:<12} {}", "", term::dim(&desktop::describe(item)));
        }
    }
}

pub fn remove_config(d: Option<Desktop>) -> Result<(), String> {
    let d = d.unwrap_or_else(|| desktop::detect().0);
    let done = desktop::remove(d)?;
    if done.is_empty() {
        println!("No Soroi config for {} to remove.", d.label());
    }
    for line in done {
        println!("{} {line}", term::green("done"));
    }
    Ok(())
}

fn pick_desktop() -> Desktop {
    let (found, how) = desktop::detect();
    println!("{}", term::bold("Desktop"));
    for (i, d) in Desktop::ALL.iter().enumerate() {
        let mark = if *d == found { term::green(&format!("found in {how}")) } else { String::new() };
        println!("  {:>2}  {:<12} {:<64} {mark}", i + 1, d.label(), term::dim(d.about()));
    }
    let default = Desktop::ALL.iter().position(|d| *d == found).unwrap_or(0) + 1;
    loop {
        let a = term::ask(&format!("Desktop [{default}]: "));
        if a.is_empty() {
            return found;
        }
        match a.parse::<usize>() {
            Ok(n) if (1..=Desktop::ALL.len()).contains(&n) => return Desktop::ALL[n - 1],
            _ => {}
        }
        if let Some(d) = Desktop::from_key(&a) {
            return d;
        }
        println!("{}", term::yellow(&format!("no desktop {a}")));
    }
}

/// Parses "1 3 beacon" or "all". "all" and an empty line mean every app that fits the desktop.
fn parse_pick(input: &str, fits: impl Fn(&App) -> bool) -> Result<Vec<&'static App>, String> {
    let input = input.trim();
    if input.is_empty() || input.eq_ignore_ascii_case("all") {
        return Ok(APPS.iter().filter(|a| fits(a)).collect());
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

fn pick_apps(d: Desktop, env: &Env) -> Vec<&'static App> {
    println!("\n{}", term::bold("Apps"));
    for (i, app) in APPS.iter().enumerate() {
        let state = if !desktop::supports(app.runs, d, env) {
            term::yellow(desktop::needs(app.runs))
        } else if packages::installed(app.name) {
            term::green("installed")
        } else {
            String::new()
        };
        println!("  {:>2}  {:<12} {:<44} {state}", i + 1, app.label, term::dim(app.about));
    }
    loop {
        let input = term::ask(&format!("Apps to set up (numbers or names, Enter for all that fit {}): ", d.label()));
        match parse_pick(&input, |a| desktop::supports(a.runs, d, env)) {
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
    debs: Vec<packages::Deb>,
    source: Vec<&'static App>,
    /// Apps setup cannot install, with the reason.
    missing: Vec<(&'static App, &'static str)>,
}

fn plan_install(o: &Options, apps: &[&'static App], source: Option<&Path>, env: &Env) -> Install {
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
    if env.apt {
        plan_debs(&mut ins, wanted);
        return ins;
    }
    if !env.arch {
        ins.missing = wanted.into_iter().map(|a| (a, "this system has neither the AUR nor apt")).collect();
        return ins;
    }
    let mut ask = Vec::new();
    for app in wanted {
        if app.packaged {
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

/// Finds the .deb of each app's current release.
fn plan_debs(ins: &mut Install, wanted: Vec<&'static App>) {
    if std::env::consts::ARCH != "x86_64" {
        ins.missing = wanted.into_iter().map(|a| (a, "the .deb packages are for x86_64 only")).collect();
        return;
    }
    let versions = match packages::released() {
        Ok(v) => v,
        Err(e) => {
            println!("{}", term::yellow(&format!("Cannot read the released versions ({e}).")));
            ins.missing = wanted.into_iter().map(|a| (a, "the released versions could not be read")).collect();
            return;
        }
    };
    for app in wanted {
        let Some(version) = versions.get(app.name).filter(|_| app.packaged) else {
            ins.missing.push((app, "no package yet"));
            continue;
        };
        let deb = packages::Deb::new(app, version);
        match packages::deb_exists(&deb) {
            Ok(true) => ins.debs.push(deb),
            Ok(false) => ins.missing.push((app, "its current release has no .deb yet")),
            // The download reports the real problem.
            Err(_) => ins.debs.push(deb),
        }
    }
}

pub fn run(mut o: Options) -> Result<(), String> {
    let ask = term::interactive() && !o.yes;
    let env = Env::read();
    let d = match o.desktop {
        Some(d) => d,
        None if ask => pick_desktop(),
        None => desktop::detect().0,
    };
    let apps = match o.apps.take() {
        Some(a) => a,
        None if o.all => APPS.iter().filter(|a| desktop::supports(a.runs, d, &env)).collect(),
        None if ask => pick_apps(d, &env),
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

    let (fit, unfit): (Vec<&'static App>, Vec<&'static App>) =
        apps.iter().copied().partition(|a| desktop::supports(a.runs, d, &env));
    let ins = plan_install(&o, &fit, source.as_deref(), &env);
    // Apps that are there after the install step. Desktop lines and themes are only for them.
    let present: Vec<&'static App> = fit
        .iter()
        .copied()
        .filter(|a| packages::installed(a.name) || !ins.missing.iter().any(|(m, _)| m.name == a.name))
        .collect();
    let dplan = (!o.no_desktop).then(|| desktop::plan(&present, d, &env, &desktop::existing(d)));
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
    for app in &unfit {
        println!("  {} {}: {}", term::yellow("Skip     "), app.name, desktop::needs(app.runs));
    }
    if !ins.aur.is_empty() {
        let via = helper.map_or(term::red("needs paru or yay"), |h| format!("with {h}"));
        println!("  Install   {} {}", ins.aur.join(" "), term::dim(&via));
    }
    if !ins.debs.is_empty() {
        let files: Vec<&str> = ins.debs.iter().map(|d| d.file.as_str()).collect();
        println!("  Install   {} {}", files.join(" "), term::dim("with apt, from the GitHub releases"));
    }
    if !ins.source.is_empty() {
        let dir = source.as_deref().map(tilde).unwrap_or_default();
        println!("  Build     {} {}", names(&ins.source), term::dim(&format!("from {dir}")));
    }
    for (app, why) in &ins.missing {
        let hint = if packages::installed(app.name) { "" } else { ". Use --source <soroi-desktop checkout>" };
        println!("  {} {}: {why}{hint}", term::yellow("Skip     "), app.name);
    }
    if let Some(p) = &dplan {
        println!("  Desktop   {}: {}", d.label(), term::dim(d.about()));
        for (_, item) in &p.keep {
            println!("{pad}{} {}", term::green("+"), desktop::describe(*item));
        }
        for (_, item, why) in &p.skip {
            println!(
                "{pad}{} {} {}",
                term::dim("-"),
                term::dim(&desktop::describe(*item)),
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
        for (title, body) in dplan.as_ref().map(desktop::preview).unwrap_or_default() {
            println!("\n{}\n{body}", term::bold(&title));
        }
        print_notes(&present, d, &env);
        println!("\n{}", term::yellow("Dry run: nothing changed. Run the same command without --dry-run to apply it."));
        return Ok(());
    }
    let wires = dplan.as_ref().is_some_and(|p| !p.keep.is_empty());
    let work = !ins.aur.is_empty() || !ins.debs.is_empty() || !ins.source.is_empty() || wires || !themed.is_empty();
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
    if !ins.debs.is_empty() {
        println!("\n{}", term::bold("Installing"));
        packages::install_debs(&ins.debs, o.yes, o.reinstall)?;
    }
    if let (Some(dir), false) = (&source, ins.source.is_empty()) {
        println!("\n{}", term::bold("Building"));
        packages::install_source(dir, &ins.source)?;
    }
    let mut failed = false;
    // Writes even an empty plan, so a new run drops the lines of apps that are no longer picked.
    if let Some(p) = &dplan {
        match desktop::write(p) {
            Ok(mut done) => {
                done.extend(desktop::start_now(p));
                if !done.is_empty() {
                    println!("\n{}", term::bold(d.label()));
                }
                for line in done {
                    println!("  {} {line}", term::green("done"));
                }
            }
            Err(e) => {
                failed = true;
                println!("\n{}\n  {} {e}", term::bold(d.label()), term::red("failed"));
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
    print_notes(&present, d, &env);
    if failed { Err("some steps failed, see above".into()) } else { Ok(()) }
}

fn print_notes(apps: &[&App], d: Desktop, env: &Env) {
    let notes: Vec<&str> = apps
        .iter()
        .filter_map(|a| a.note)
        .filter(|(runs, _)| desktop::supports(*runs, d, env))
        .map(|(_, n)| n)
        .collect();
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
        assert_eq!(parse_pick("", |_| true).unwrap().len(), APPS.len());
        assert!(parse_pick("all", |a| a.name != "lineup").unwrap().iter().all(|a| a.name != "lineup"));
        let p = parse_pick("1, beacon 1 Latch", |_| true).unwrap();
        let n: Vec<&str> = p.iter().map(|a| a.name).collect();
        assert_eq!(n, ["lookout", "beacon", "latch"]);
        assert!(parse_pick("99", |_| true).is_err());
    }
}
