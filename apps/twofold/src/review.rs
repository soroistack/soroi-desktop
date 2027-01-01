//! A review: the list of changes, and what each of them shows before and after. It is a JSON file that an AI agent writes.
//! Files of the before-after skill open too.

use std::path::{Path, PathBuf};

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Before,
    After,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::Before, Side::After];

    pub fn key(self) -> &'static str {
        ["before", "after"][self as usize]
    }

    pub fn label(self) -> &'static str {
        ["Before", "After"][self as usize]
    }

    pub fn other(self) -> Side {
        Side::BOTH[1 - self as usize]
    }
}

#[derive(Debug, Default)]
pub struct Review {
    pub file: PathBuf,
    pub title: String,
    pub changes: Vec<Change>,
    pub serve: Option<String>,
    /// Kept out of the title bar: a test user for each side.
    pub logins: [Option<Login>; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub user: String,
    pub password: String,
    pub note: String,
}

#[derive(Debug)]
pub struct Change {
    pub title: String,
    pub description: String,
    pub checks: Vec<String>,
    /// `None`: it did not exist on this side.
    pub sides: [Option<View>; 2],
    /// A picture of the design. It can take the place of the old version.
    pub design: Option<PathBuf>,
    /// The width of the page or the window, when this change needs its own.
    pub width: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct View {
    pub shows: Shows,
    pub marks: Vec<Mark>,
    pub note: String,
}

#[derive(Clone, Debug)]
pub enum Shows {
    Page(Box<PageSpec>),
    Picture(PathBuf),
    Program(ProgramSpec),
}

#[derive(Clone, Debug)]
pub struct PageSpec {
    pub url: String,
    pub steps: Value,
    pub storage: Value,
    pub scheme: Option<String>,
    pub auth: Option<Auth>,
}

/// Logs a page in without the person: cookies in a curl file, and a command that writes new ones.
#[derive(Clone, Debug)]
pub struct Auth {
    pub cookies: PathBuf,
    pub refresh: Option<String>,
    pub logged_out: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProgramSpec {
    pub run: String,
    pub dir: PathBuf,
    pub env: Vec<(String, String)>,
    pub size: Option<(i32, i32)>,
}

/// The part that changed: a selector on a page, or a place in pixels in a picture or a program.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Css { css: String, label: String },
    Area { area: [f32; 4], label: String },
}

/// The window of a program with a marked place always has the same size, so the place fits.
pub const PROGRAM_SIZE: (i32, i32) = (1280, 800);

impl ProgramSpec {
    /// The command without the folder of its program.
    pub fn short(&self) -> String {
        let run = self.run.trim_start_matches("exec ").replace(['\'', '"'], "");
        let (program, rest) = run.split_once(' ').unwrap_or((&run, ""));
        format!("{} {rest}", program.rsplit('/').next().unwrap_or_default()).trim_end().into()
    }
}

const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

pub fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| PICTURES.contains(&e.to_lowercase().as_str()))
}

impl View {
    /// What the pane shows, as the person knows it.
    pub fn address(&self) -> String {
        match &self.shows {
            Shows::Page(page) => page.url.clone(),
            Shows::Picture(file) => file.display().to_string(),
            Shows::Program(program) => program.run.clone(),
        }
    }
}

impl Review {
    pub fn load(file: &Path) -> Result<Review, String> {
        let file = std::fs::canonicalize(file).map_err(|e| format!("cannot open {}: {e}", file.display()))?;
        let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let json = serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON: {e}", file.display()))?;
        Review::parse(&json, &file).map_err(|e| format!("{}: {e}", file.display()))
    }

    fn parse(json: &Value, file: &Path) -> Result<Review, String> {
        let dir = file.parent().unwrap_or(Path::new("/"));
        let items = json["items"].as_array().filter(|i| !i.is_empty()).ok_or("it needs a list of \"items\"")?;
        let mut changes = Vec::new();
        for (at, item) in items.iter().enumerate() {
            changes.push(change(json, item, dir, at).map_err(|e| format!("change {}: {e}", at + 1))?);
        }
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        Ok(Review {
            file: file.into(),
            title: text(&json["title"]).unwrap_or_else(|| name.into()),
            changes,
            serve: text(&json["serve"]),
            logins: Side::BOTH.map(|side| login(per_side(&json["login"], side))),
        })
    }

    /// Two pictures, pages or commands, without a file.
    pub fn of_two(before: &str, after: &str, run: bool) -> Result<Review, String> {
        let dir = std::env::current_dir().unwrap_or_default();
        let name = |s: &str| {
            if run {
                "program"
            } else if s.contains("://") {
                "page"
            } else {
                "picture"
            }
        };
        let side = |s: &str| if run { serde_json::json!({ "run": s }) } else { s.into() };
        let title = format!("Two {}s", name(before));
        let json = serde_json::json!({ "title": title, "items": [{ "title": title, "before": side(before), "after": side(after) }] });
        Review::parse(&json, &dir.join("review.json"))
    }
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.trim().is_empty()).map(String::from)
}

fn list(value: &Value) -> Vec<Value> {
    match value {
        Value::Null => vec![],
        Value::Array(list) => list.clone(),
        one => vec![one.clone()],
    }
}

/// One value for both sides, or `{ "before": ..., "after": ... }`.
fn per_side(value: &Value, side: Side) -> &Value {
    if value.get("before").is_some() || value.get("after").is_some() { &value[side.key()] } else { value }
}

fn login(value: &Value) -> Option<Login> {
    let get = |name: &str| text(&value[name]).unwrap_or_default();
    text(&value["user"]).map(|user| Login { user, password: get("password"), note: get("note") })
}

fn path(dir: &Path, name: &str) -> PathBuf {
    match (name.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => dir.join(name),
    }
}

fn picture(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let file = path(dir, name);
    if file.is_file() { Ok(file) } else { Err(format!("there is no picture {}", file.display())) }
}

fn change(review: &Value, item: &Value, dir: &Path, at: usize) -> Result<Change, String> {
    let checks: Vec<String> = list(&item["checks"]).iter().filter_map(text).collect();
    let title = text(&item["title"]).or_else(|| checks.first().filter(|_| checks.len() == 1).cloned());
    let title = title.unwrap_or_else(|| format!("Change {}", at + 1));
    let mut sides = [None, None];
    for side in Side::BOTH {
        let spec = &item[side.key()];
        if *spec != Value::Bool(false) {
            sides[side as usize] = Some(view(review, item, side, dir).map_err(|e| format!("{}: {e}", side.key()))?);
        }
    }
    Ok(Change {
        checks: if checks.len() == 1 && checks[0] == title { vec![] } else { checks },
        title,
        description: text(&item["description"]).unwrap_or_default(),
        sides,
        design: text(&item["design"]).map(|d| picture(dir, &d)).transpose()?,
        width: item["width"].as_i64().map(|w| w.clamp(240, 7680) as i32),
    })
}

fn view(review: &Value, item: &Value, side: Side, dir: &Path) -> Result<View, String> {
    let spec = &item[side.key()];
    let get = |name: &str| if spec[name].is_null() { &item[name] } else { &spec[name] };
    let plain = spec.as_str().map(String::from);
    let base = text(&review[side.key()]);

    let image = text(get("image"));
    let as_file = plain.as_ref().filter(|p| !p.contains("://") && (base.is_none() || !p.starts_with('/')));
    let shows = if let Some(run) = text(get("run")) {
        let env = get("env").as_object().into_iter().flatten();
        let size = get("size").as_array().and_then(|s| Some((s.first()?.as_i64()? as i32, s.get(1)?.as_i64()? as i32)));
        Shows::Program(ProgramSpec {
            run,
            dir: text(get("dir")).map_or(dir.into(), |d| path(dir, &d)),
            env: env.map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), String::from))).collect(),
            size: size.map(|(w, h)| (w.clamp(100, 7680), h.clamp(100, 4320))),
        })
    } else if let Some(name) = image.or_else(|| as_file.filter(|p| is_picture(Path::new(p))).cloned()) {
        Shows::Picture(picture(dir, &name)?)
    } else {
        let auth = &review["auth"];
        let of_side = |name: &str| text(per_side(&auth[name], side));
        let address = plain.or_else(|| text(&spec["url"])).or_else(|| text(&spec["path"]));
        let address = address.or_else(|| text(&item["url"])).or_else(|| text(&item["path"]));
        Shows::Page(Box::new(PageSpec {
            url: address_of(base.as_deref(), address.as_deref(), dir)?,
            steps: list(get("actions")).into(),
            storage: get("storage").clone(),
            scheme: text(get("colorScheme")),
            auth: of_side("cookies").map(|cookies| Auth {
                cookies: path(dir, &cookies),
                refresh: of_side("refresh"),
                logged_out: of_side("loggedOut").unwrap_or("login".into()),
            }),
        }))
    };

    let mut marks: Vec<Mark> = list(get("selector")).iter().filter_map(css).collect();
    let areas = get("region");
    let one = areas.as_array().is_some_and(|a| a.first().is_some_and(Value::is_number));
    for value in if one { vec![areas.clone()] } else { list(areas) } {
        marks.push(area(&value).ok_or("a region is [x, y, width, height], or an object with these names")?);
    }
    Ok(View { shows, marks, note: text(&spec["note"]).unwrap_or_default() })
}

fn css(value: &Value) -> Option<Mark> {
    let css = text(value).or_else(|| text(&value["css"]))?;
    Some(Mark::Css { css, label: text(&value["label"]).unwrap_or_default() })
}

fn area(value: &Value) -> Option<Mark> {
    let number =
        |at: usize, name: &str| value.get(at).or_else(|| value.get(name)).and_then(Value::as_f64).map(|n| n as f32);
    let area = [number(0, "x")?, number(1, "y")?, number(2, "width")?, number(3, "height")?];
    Some(Mark::Area { area, label: text(&value["label"]).unwrap_or_default() })
}

fn address_of(base: Option<&str>, address: Option<&str>, dir: &Path) -> Result<String, String> {
    let Some(base) = base else {
        let address = address.ok_or("it needs a path, a url, an image or a command to run")?;
        if address.contains("://") {
            return Ok(address.into());
        }
        let file = path(dir, address);
        return if file.is_file() {
            Ok(format!("file://{}", file.display()))
        } else {
            Err(format!("{address} is no address and no file"))
        };
    };
    let address = address.unwrap_or("/");
    if address.contains("://") {
        return Ok(address.into());
    }
    let start = base.find("://").map_or(0, |at| at + 3);
    let origin = &base[..base[start..].find('/').map_or(base.len(), |at| start + at)];
    Ok(if address.starts_with('/') {
        format!("{origin}{address}")
    } else {
        format!("{}/{address}", base.trim_end_matches('/'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(json: Value) -> Result<Review, String> {
        Review::parse(&json, Path::new("/reviews/a.json"))
    }

    fn url(review: &Review, change: usize, side: Side) -> &str {
        match &review.changes[change].sides[side as usize].as_ref().unwrap().shows {
            Shows::Page(page) => &page.url,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn opens_a_file_of_the_before_after_skill() {
        let review = parse(json!({
            "title": "IB-123 Checkout",
            "before": "http://localhost:3000",
            "after": "http://shop.test:3001/",
            "serve": "./start.sh",
            "login": { "before": { "user": "a@b.test", "password": "x" }, "after": { "user": "c@d.test" } },
            "auth": { "cookies": "jar.txt", "loggedOut": "sisse" },
            "items": [
                { "title": "Pay", "path": "/checkout?id=1", "selector": "#pay", "after": { "path": "/checkout?id=2" } },
                { "checks": ["Only here"], "path": "/promo", "before": false,
                  "selector": [{ "css": "h1", "label": "Title" }, "main"] },
                { "title": "Code", "before": false, "after": false, "description": "Faster" }
            ]
        }))
        .unwrap();
        assert_eq!(url(&review, 0, Side::Before), "http://localhost:3000/checkout?id=1");
        assert_eq!(url(&review, 0, Side::After), "http://shop.test:3001/checkout?id=2");
        assert_eq!(review.serve.as_deref(), Some("./start.sh"));
        assert_eq!(review.changes[1].title, "Only here");
        assert!(review.changes[1].sides[0].is_none() && review.changes[1].checks.is_empty());
        let marks = &review.changes[1].sides[1].as_ref().unwrap().marks;
        assert_eq!(marks[0], Mark::Css { css: "h1".into(), label: "Title".into() });
        assert_eq!(marks.len(), 2);
        assert_eq!(review.logins[1].as_ref().unwrap().user, "c@d.test");
        assert!(review.changes[2].sides.iter().all(Option::is_none));
    }

    #[test]
    fn a_side_can_be_a_program_with_a_marked_place() {
        let review = parse(json!({ "items": [{
            "title": "Jump",
            "before": { "run": "./old", "dir": "game" },
            "after": { "run": "./new", "env": { "LEVEL": 3 } },
            "size": [1024, 768],
            "region": [10, 20, 300, 40]
        }] }))
        .unwrap();
        let view = review.changes[0].sides[1].as_ref().unwrap();
        let Shows::Program(program) = &view.shows else { panic!() };
        assert_eq!((program.size, program.env[0].1.as_str()), (Some((1024, 768)), "3"));
        assert_eq!(view.marks, [Mark::Area { area: [10.0, 20.0, 300.0, 40.0], label: String::new() }]);
    }

    #[test]
    fn a_wrong_file_says_which_change_is_wrong() {
        let error = |json| parse(json).unwrap_err();
        assert!(error(json!({ "items": [] })).contains("items"));
        let missing = error(json!({ "items": [{ "title": "A", "before": "no.png", "after": "no.png" }] }));
        assert!(missing.starts_with("change 1: before: there is no picture"), "{missing}");
    }
}
