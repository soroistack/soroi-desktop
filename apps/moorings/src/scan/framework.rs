//! Names the tool behind a server, from its command lines and its package.json.

use std::path::Path;

use serde_json::Value;

use super::procs::Info;

/// Tools that a command names directly, best match first.
const TOOLS: &[(&str, &str)] = &[
    ("next", "Next.js"),
    ("next-server", "Next.js"),
    ("nuxt", "Nuxt"),
    ("astro", "Astro"),
    ("react-router", "React Router"),
    ("remix", "Remix"),
    ("gatsby", "Gatsby"),
    ("ng", "Angular"),
    ("storybook", "Storybook"),
    ("wrangler", "Wrangler"),
    ("expo", "Expo"),
    ("metro", "Metro"),
    ("eleventy", "Eleventy"),
    ("hugo", "Hugo"),
    ("jekyll", "Jekyll"),
    ("puma", "Rails"),
    ("rails", "Rails"),
    ("uvicorn", "Uvicorn"),
    ("gunicorn", "Gunicorn"),
    ("flask", "Flask"),
    ("jupyter-lab", "Jupyter"),
    ("phx.server", "Phoenix"),
    ("webpack", "Webpack"),
    ("webpack-dev-server", "Webpack"),
    ("parcel", "Parcel"),
    ("http-server", "Static files"),
    ("http.server", "Static files"),
];

/// Frameworks that run on Vite or on a custom server, so only package.json names them.
const DEPS: &[(&str, &str)] = &[
    ("@tanstack/react-start", "TanStack Start"),
    ("@sveltejs/kit", "SvelteKit"),
    ("@react-router/dev", "React Router"),
    ("@solidjs/start", "SolidStart"),
    ("next", "Next.js"),
    ("nuxt", "Nuxt"),
    ("astro", "Astro"),
];

const SERVERS: &[(&str, &str)] =
    &[("hono", "Hono"), ("fastify", "Fastify"), ("@nestjs/core", "NestJS"), ("express", "Express"), ("vite", "Vite")];

fn token(arg: &str) -> &str {
    let base = arg.rsplit('/').next().unwrap_or(arg);
    [".js", ".mjs", ".cjs", ".ts"].iter().find_map(|e| base.strip_suffix(e)).unwrap_or(base)
}

pub fn detect(procs: &[&Info], cwd: &Path, top: &Path) -> String {
    let has = |t: &str| procs.iter().any(|p| p.args.iter().take(6).any(|a| token(a) == t));
    let has_arg = |t: &str| procs.iter().any(|p| p.args.iter().any(|a| a == t));
    if has("artisan") || cwd.join("artisan").exists() && has("server") {
        return if has("vite") { "Laravel and Vite".into() } else { "Laravel".into() };
    }
    if has("manage") || has("manage.py") {
        return "Django".into();
    }
    // "serve" is also a common subcommand, so only the program itself counts.
    if procs.iter().any(|p| p.args.iter().take(2).any(|a| token(a) == "serve" && a != "serve")) {
        return "Static files".into();
    }
    if let Some((_, name)) = TOOLS.iter().find(|(t, _)| has(t)) {
        return (*name).into();
    }
    let deps = package(cwd, top);
    let dep = |list: &[(&str, &'static str)]| list.iter().find(|(d, _)| deps.iter().any(|x| x == d)).map(|(_, n)| *n);
    let vite = has("vite");
    if vite && deps.iter().any(|d| d == "laravel-vite-plugin") {
        return "Laravel Vite".into();
    }
    if let Some(n) = dep(DEPS) {
        return n.into();
    }
    if vite {
        return "Vite".into();
    }
    let exe = procs.first().map_or("", |p| p.exe_name());
    let runtime = runtime(exe).unwrap_or_default();
    if matches!(runtime, "Node" | "Bun" | "Deno")
        && let Some(n) = dep(SERVERS)
    {
        return n.into();
    }
    if exe.starts_with("php") && has_arg("-S") {
        return "PHP".into();
    }
    if !runtime.is_empty() {
        return runtime.into();
    }
    let path = procs.first().map(|p| p.exe.display().to_string()).unwrap_or_default();
    if path.contains("/target/") {
        "Rust".into()
    } else if path.contains("go-build") || top.join("go.mod").exists() {
        "Go".into()
    } else {
        exe.to_string()
    }
}

/// The language runtime behind an executable name, like "python3.14".
pub fn runtime(exe: &str) -> Option<&'static str> {
    let base = exe.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    Some(match base {
        "node" | "nodejs" => "Node",
        "bun" => "Bun",
        "deno" => "Deno",
        "python" | "pypy" => "Python",
        "php" => "PHP",
        "ruby" => "Ruby",
        "java" => "Java",
        "dotnet" => ".NET",
        "beam.smp" => "Elixir",
        "hugo" => "Hugo",
        "workerd" => "Wrangler",
        _ => return None,
    })
}

/// Dependency names of the nearest package.json, up to the checkout's root.
fn package(cwd: &Path, top: &Path) -> Vec<String> {
    for d in cwd.ancestors() {
        if let Ok(text) = std::fs::read_to_string(d.join("package.json")) {
            return deps(&text);
        }
        if d == top {
            break;
        }
    }
    Vec::new()
}

fn deps(text: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    ["dependencies", "devDependencies"]
        .iter()
        .filter_map(|k| v[*k].as_object())
        .flat_map(|o| o.keys().cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(exe: &str, args: &[&str]) -> Info {
        Info { exe: exe.into(), args: args.iter().map(|a| a.to_string()).collect(), ..Info::default() }
    }

    #[test]
    fn from_commands() {
        let none = Path::new("/nonexistent");
        let of = |i: &Info| detect(&[i], none, none);
        assert_eq!(of(&info("/usr/bin/node", &["node", "/p/node_modules/.bin/../vite/bin/vite.js", "dev"])), "Vite");
        assert_eq!(of(&info("/usr/bin/python3.14", &["python3", "-m", "http.server", "3000"])), "Static files");
        assert_eq!(of(&info("/usr/bin/php", &["php", "artisan", "serve"])), "Laravel");
        assert_eq!(of(&info("/usr/bin/php", &["php", "-S", "localhost:80"])), "PHP");
        assert_eq!(of(&info("/p/target/debug/api", &["target/debug/api"])), "Rust");
        assert_eq!(of(&info("/usr/bin/node", &["node", "index.js"])), "Node");
        assert_eq!(runtime("python3.14"), Some("Python"));
        assert_eq!(runtime("slack"), None);
    }

    #[test]
    fn reads_dependencies() {
        let v = deps(r#"{"dependencies":{"hono":"1"},"devDependencies":{"vite":"8"}}"#);
        assert_eq!(v, vec!["hono".to_string(), "vite".to_string()]);
        assert!(deps("nope").is_empty());
    }
}
