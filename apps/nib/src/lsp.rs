//! Language servers: starting them, keeping them up to date and asking them things.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::buffer::{BufId, Diag, Role};
use crate::color::Style;
use crate::editor::{Editor, Float, ListItem, Mode, Msg, Tx};
use crate::picker::Item;
use crate::text::{Pos, Text, from_utf16, pos, to_utf16};

type Then = Box<dyn FnOnce(&mut Editor, Value)>;

pub struct Client {
    pub name: &'static str,
    pub root: PathBuf,
    child: Child,
    to: Sender<Vec<u8>>,
    pub caps: Value,
    ready: bool,
    settings: Value,
    next: i64,
    waiting: HashMap<i64, Then>,
    /// The version of each open file the server knows.
    open: HashMap<BufId, i64>,
    /// Diagnostics come only when asked for.
    pull: bool,
    pulling: HashMap<BufId, i64>,
}

#[derive(Default)]
pub struct Lsp {
    pub clients: BTreeMap<usize, Client>,
    next: usize,
    /// Servers that start now or that failed.
    tried: HashSet<(&'static str, PathBuf)>,
    pub failed: Vec<String>,
    /// Uses of the name under the cursor.
    pub marks: Vec<(BufId, Pos, Pos)>,
    marks_at: Option<(BufId, u64, Pos)>,
    pub hints: HashMap<BufId, (u64, Vec<(Pos, String)>)>,
    pub progress: BTreeMap<(usize, String), String>,
    /// When to ask for diagnostics, and hints for the text as it is.
    due: Option<Instant>,
    /// Diagnostics that came while typing.
    later: Vec<(usize, BufId, Vec<Diag>)>,
}

impl Lsp {
    pub fn busy(&self) -> bool {
        !self.progress.is_empty() || self.due.is_some()
    }
}

struct Server {
    name: &'static str,
    cmd: &'static [&'static str],
    /// Language ids.
    kinds: &'static [&'static str],
    /// Files that mark the root. An empty list falls back to the repository or the folder.
    marks: &'static [&'static str],
    /// Starts only when a mark is there or package.json names this package.
    needs: Option<&'static str>,
}

const JS: &[&str] = &["javascript", "javascriptreact", "typescript", "typescriptreact"];
const LOCKS: &[&str] = &["package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lockb", "bun.lock"];

const SERVERS: &[Server] = &[
    Server { name: "tsc", cmd: &["tsc", "--lsp", "--stdio"], kinds: JS, marks: LOCKS, needs: None },
    Server {
        name: "oxlint",
        cmd: &["oxlint", "--lsp"],
        kinds: &["javascript", "javascriptreact", "typescript", "typescriptreact", "vue", "svelte", "astro"],
        marks: &[".oxlintrc.json", ".oxlintrc.jsonc", "oxlint.config.ts"],
        needs: Some("oxlint"),
    },
    Server {
        name: "eslint",
        cmd: &["vscode-eslint-language-server", "--stdio"],
        kinds: &["javascript", "javascriptreact", "typescript", "typescriptreact", "vue", "svelte", "astro"],
        marks: &[
            ".eslintrc",
            ".eslintrc.js",
            ".eslintrc.cjs",
            ".eslintrc.yaml",
            ".eslintrc.yml",
            ".eslintrc.json",
            "eslint.config.js",
            "eslint.config.mjs",
            "eslint.config.cjs",
            "eslint.config.ts",
            "eslint.config.mts",
            "eslint.config.cts",
        ],
        needs: Some("eslintConfig"),
    },
    Server {
        name: "tailwindcss",
        cmd: &["tailwindcss-language-server", "--stdio"],
        kinds: &[
            "html",
            "blade",
            "php",
            "css",
            "scss",
            "javascript",
            "javascriptreact",
            "typescript",
            "typescriptreact",
            "vue",
            "svelte",
            "astro",
        ],
        marks: &["tailwind.config.js", "tailwind.config.cjs", "tailwind.config.mjs", "tailwind.config.ts"],
        needs: Some("tailwindcss"),
    },
    Server {
        name: "html",
        cmd: &["vscode-html-language-server", "--stdio"],
        kinds: &["html"],
        marks: &["package.json"],
        needs: None,
    },
    Server {
        name: "jsonls",
        cmd: &["vscode-json-language-server", "--stdio"],
        kinds: &["json"],
        marks: &[],
        needs: None,
    },
    Server { name: "yamlls", cmd: &["yaml-language-server", "--stdio"], kinds: &["yaml"], marks: &[], needs: None },
    Server {
        name: "lua_ls",
        cmd: &["lua-language-server"],
        kinds: &["lua"],
        marks: &[".luarc.json", ".luarc.jsonc", ".stylua.toml", "stylua.toml"],
        needs: None,
    },
    Server {
        name: "intelephense",
        cmd: &["intelephense", "--stdio"],
        kinds: &["php"],
        marks: &["composer.json"],
        needs: None,
    },
    Server {
        name: "pyright",
        cmd: &["pyright-langserver", "--stdio"],
        kinds: &["python"],
        marks: &["pyrightconfig.json", "pyproject.toml", "setup.py", "setup.cfg", "requirements.txt", "Pipfile"],
        needs: None,
    },
    Server { name: "rust-analyzer", cmd: &["rust-analyzer"], kinds: &["rust"], marks: &["Cargo.lock"], needs: None },
    Server { name: "gopls", cmd: &["gopls"], kinds: &["go"], marks: &["go.work", "go.mod"], needs: None },
];

fn settings_for(name: &str, root: &Path) -> Value {
    match name {
        "tsc" => json!({ "js/ts": { "inlayHints": {
            "parameterNames": { "enabled": "literals", "suppressWhenArgumentMatchesName": true },
            "parameterTypes": { "enabled": true }, "variableTypes": { "enabled": true },
            "propertyDeclarationTypes": { "enabled": true }, "functionLikeReturnTypes": { "enabled": true },
            "enumMemberValues": { "enabled": true },
        } } }),
        "eslint" => json!({
            "validate": "on", "useESLintClass": false, "experimental": {}, "format": true, "quiet": false,
            "codeActionOnSave": { "enable": false, "mode": "all" }, "onIgnoredFiles": "off",
            "rulesCustomizations": [], "run": "onType", "problems": { "shortenToSingleLine": false },
            "nodePath": "", "workingDirectory": { "mode": "auto" },
            "codeAction": {
                "disableRuleComment": { "enable": true, "location": "separateLine" },
                "showDocumentation": { "enable": true },
            },
            "workspaceFolder": { "uri": uri(root), "name": name_of(root) },
        }),
        "tailwindcss" => json!({ "editor": { "tabSize": 2 }, "tailwindCSS": {
            "validate": true,
            "lint": {
                "cssConflict": "warning", "invalidApply": "error", "invalidScreen": "error", "invalidVariant": "error",
                "invalidConfigPath": "error", "invalidTailwindDirective": "error", "recommendedVariantOrder": "warning",
            },
            "classAttributes": ["class", "className", "class:list", "classList", "ngClass"],
            "includeLanguages": { "blade": "html" },
        } }),
        "yamlls" => {
            json!({ "redhat": { "telemetry": { "enabled": false } }, "yaml": { "format": { "enable": true } } })
        }
        "lua_ls" => json!({ "Lua": {
            "completion": { "callSnippet": "Replace" }, "hint": { "enable": true, "semicolon": "Disable" },
            "diagnostics": { "disable": ["missing-fields"] }, "telemetry": { "enable": false },
        } }),
        "intelephense" => json!({ "intelephense": {
            "telemetry": { "enabled": false },
            "files": { "maxSize": 1000000, "exclude": ["**/.git/**", "**/node_modules/**", "**/vendor/**/{Tests,tests}/**"] },
        } }),
        "pyright" => json!({ "pyright": { "disableTaggedHints": true }, "python": { "analysis": {
            "autoSearchPaths": true, "useLibraryCodeForTypes": true, "diagnosticMode": "openFilesOnly",
        } } }),
        _ => json!({}),
    }
}

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn uri(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for b in p.as_os_str().as_bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => s.push(*b as char),
            b => s += &format!("%{b:02X}"),
        }
    }
    s
}

pub fn from_uri(s: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let b = s.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| std::str::from_utf8(b.get(i + 1..i + 3)?).ok().and_then(|h| u8::from_str_radix(h, 16).ok()));
        match hex.flatten() {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// Finds a program: first in the project, then where Mason puts them, then in PATH.
pub fn program(name: &str, from: &Path) -> Option<PathBuf> {
    if name.contains('/') {
        return Some(crate::settings::home(name)).filter(|p| p.is_file());
    }
    let own = from.ancestors().map(|a| a.join("node_modules/.bin").join(name));
    let mason = dirs::data_dir().map(|d| d.join("nvim/mason/bin").join(name));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::split_paths(&path).map(|p| p.join(name)).collect::<Vec<_>>();
    own.chain(mason).chain(path).find(|p| p.is_file())
}

/// Only TypeScript 7 and newer can be a language server.
fn tsc(from: &Path) -> Option<PathBuf> {
    let new = |p: &PathBuf| {
        let out = Command::new(p).arg("--version").output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).into_owned();
        let major: u32 = s.split_whitespace().last()?.split('.').next()?.parse().ok()?;
        (major >= 7).then_some(())
    };
    let own = from.ancestors().flat_map(|a| ["tsc", "tsgo"].map(|n| a.join("node_modules/.bin").join(n)));
    let mason = dirs::data_dir().map(|d| d.join("nvim/mason/bin/tsc"));
    own.chain(mason)
        .chain(["tsc", "tsgo"].iter().filter_map(|n| program(n, Path::new("/"))))
        .filter(|p| p.is_file())
        .find(|p| new(p).is_some())
}

fn root_of(s: &Server, path: &Path, cwd: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let up = |f: &dyn Fn(&Path) -> bool| dir.ancestors().find(|a| f(a)).map(Path::to_path_buf);
    let git = up(&|a| a.join(".git").exists());
    let inside = |a: &Path| git.as_deref().is_none_or(|g| a.starts_with(g));
    let hit = up(&|a| inside(a) && s.marks.iter().any(|m| a.join(m).exists()));
    if let Some(package) = s.needs {
        let quoted = format!("\"{package}\"");
        let named =
            || up(&|a| inside(a) && std::fs::read_to_string(a.join("package.json")).is_ok_and(|t| t.contains(&quoted)));
        let hit = hit.or_else(named)?;
        // The linters start at the project, so they see all of its packages.
        return Some(if s.name == "eslint" { git.unwrap_or(hit) } else { hit });
    }
    hit.or(git).or_else(|| path.starts_with(cwd).then(|| cwd.to_path_buf())).or(Some(dir.to_path_buf()))
}

fn capabilities() -> Value {
    json!({
        "general": { "positionEncodings": ["utf-16"] },
        "workspace": {
            "applyEdit": true, "configuration": true, "workspaceFolders": true,
            "workspaceEdit": { "documentChanges": true, "resourceOperations": ["create", "rename", "delete"] },
            "symbol": {}, "didChangeConfiguration": {},
        },
        "window": { "workDoneProgress": true, "showDocument": { "support": true } },
        "textDocument": {
            "synchronization": { "didSave": true },
            "completion": {
                "contextSupport": true,
                "completionItem": {
                    "snippetSupport": true, "documentationFormat": ["markdown", "plaintext"], "deprecatedSupport": true,
                    "labelDetailsSupport": true, "commitCharactersSupport": false, "insertReplaceSupport": false,
                    "resolveSupport": { "properties": ["documentation", "detail", "additionalTextEdits"] },
                },
                "completionList": { "itemDefaults": ["editRange", "insertTextFormat", "data"] },
            },
            "hover": { "contentFormat": ["markdown", "plaintext"] },
            "signatureHelp": { "signatureInformation": {
                "documentationFormat": ["markdown", "plaintext"], "activeParameterSupport": true,
                "parameterInformation": { "labelOffsetSupport": true },
            } },
            "definition": { "linkSupport": true }, "declaration": { "linkSupport": true },
            "typeDefinition": { "linkSupport": true }, "implementation": { "linkSupport": true },
            "references": {}, "documentHighlight": {}, "rename": {}, "formatting": {}, "inlayHint": {},
            "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
            "codeAction": {
                "codeActionLiteralSupport": { "codeActionKind": { "valueSet": ["", "quickfix", "refactor", "source"] } },
                "dataSupport": true, "isPreferredSupport": true, "resolveSupport": { "properties": ["edit"] },
            },
            "publishDiagnostics": { "relatedInformation": true, "tagSupport": { "valueSet": [1, 2] } },
            "diagnostic": { "dynamicRegistration": true },
        },
    })
}

/// Reads messages until the server ends.
fn listen(out: impl Read, id: usize, tx: Tx) {
    let mut r = BufReader::new(out);
    let mut line = String::new();
    loop {
        let mut len = 0;
        loop {
            line.clear();
            if !matches!(r.read_line(&mut line), Ok(n) if n > 0) {
                let _ = tx.send(Msg::LspGone(id));
                return;
            }
            let l = line.trim();
            if l.is_empty() {
                break;
            }
            if let Some(n) = l.to_ascii_lowercase().strip_prefix("content-length:") {
                len = n.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0; len];
        if r.read_exact(&mut body).is_err() {
            let _ = tx.send(Msg::LspGone(id));
            return;
        }
        if let Ok(v) = serde_json::from_slice(&body) {
            let _ = tx.send(Msg::Lsp(id, v));
        }
    }
}

impl Client {
    fn send(&self, v: Value) {
        let body = v.to_string();
        let _ = self.to.send(format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes());
    }

    fn notify(&self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn request(&mut self, method: &str, params: Value, then: Then) -> i64 {
        self.next += 1;
        self.waiting.insert(self.next, then);
        self.send(json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params }));
        self.next
    }

    /// The server can do something, by the name of its capability.
    pub fn can(&self, what: &str) -> bool {
        match &self.caps[what] {
            Value::Bool(b) => *b,
            Value::Null => false,
            _ => true,
        }
    }

    fn config(&self, section: &str) -> Value {
        if section.is_empty() || self.name == "eslint" {
            return self.settings.clone();
        }
        let mut v = &self.settings;
        for p in section.split('.') {
            v = &v[p];
        }
        v.clone()
    }
}

fn diag_of(d: &Value, t: &Text) -> Diag {
    let (a, b) = range_of(&d["range"], t);
    let code = match &d["code"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    Diag {
        start: a,
        end: b,
        severity: d["severity"].as_u64().unwrap_or(1) as u8,
        message: d["message"].as_str().unwrap_or("").to_string(),
        source: d["source"].as_str().unwrap_or("").to_string(),
        code,
        raw: d.clone(),
    }
}

fn pos_of(v: &Value, t: &Text) -> Pos {
    let line = v["line"].as_u64().unwrap_or(0) as usize;
    if line > t.last() {
        return t.end();
    }
    pos(line, from_utf16(t.line(line), v["character"].as_u64().unwrap_or(0) as usize))
}

pub fn range_of(v: &Value, t: &Text) -> (Pos, Pos) {
    (pos_of(&v["start"], t), pos_of(&v["end"], t))
}

fn at(p: Pos, t: &Text) -> Value {
    json!({ "line": p.line, "character": to_utf16(t.line(p.line), p.col) })
}

/// The text after a list of server edits.
fn with_edits(t: &Text, edits: &[Value]) -> Text {
    let mut t = t.clone();
    let mut v: Vec<(Pos, Pos, &str)> = edits
        .iter()
        .map(|e| {
            let (a, b) = range_of(&e["range"], &t);
            (a, b, e["newText"].as_str().unwrap_or(""))
        })
        .collect();
    // From the end, so earlier places stay right. Edits at one place keep their order.
    v.sort_by_key(|e| (e.0, e.1));
    // An edit past the last line means the end of the file.
    for (a, b, new) in v.into_iter().rev() {
        t.replace(a, b.max(a), &new.replace("\r\n", "\n"));
    }
    if t.len() > 1
        && t.line(t.last()).is_empty()
        && edits.iter().any(|e| e["newText"].as_str().is_some_and(|s| s.ends_with('\n')))
    {
        t.lines.pop();
    }
    t
}

/// Markdown text from the forms servers send it in.
pub fn markdown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(markdown).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n"),
        Value::Object(o) => {
            let s = o.get("value").and_then(|v| v.as_str()).unwrap_or("");
            match o.get("language").and_then(|l| l.as_str()) {
                Some(l) => format!("```{l}\n{s}\n```"),
                None => s.to_string(),
            }
        }
        _ => String::new(),
    }
}

impl Editor {
    // ---- starting

    /// Starts the servers a file needs and tells them about it.
    pub fn lsp_open(&mut self, id: BufId) {
        let Some(b) = self.bufs.get(&id).filter(|b| b.is_file()) else { return };
        let (Some(path), kind) = (b.path.clone(), b.kind.lsp) else { return };
        for s in SERVERS.iter().filter(|s| s.kinds.contains(&kind)) {
            if self.settings.servers.get(s.name).is_some_and(|c| c.is_empty()) {
                continue;
            }
            let Some(root) = root_of(s, &path, &self.cwd) else { continue };
            let known = self
                .lsp
                .clients
                .iter()
                .find(|(_, c)| c.name == s.name && (c.root == root || path.starts_with(&c.root)));
            if let Some((c, _)) = known {
                let c = *c;
                self.did_open(c, id);
            } else if self.lsp.tried.insert((s.name, root.clone())) {
                self.start_server(s, root);
            }
        }
    }

    fn start_server(&mut self, s: &'static Server, root: PathBuf) {
        let own = self.settings.servers.get(s.name).cloned();
        self.spawn(move || {
            let mut args: Vec<String> = match &own {
                Some(c) => c.split_whitespace().map(String::from).collect(),
                None => s.cmd.iter().map(|c| c.to_string()).collect(),
            };
            let name = args.remove(0);
            let bin = if s.name == "tsc" && own.is_none() { tsc(&root) } else { program(&name, &root) };
            let run = bin.map(|b| {
                Command::new(b)
                    .args(&args)
                    .current_dir(&root)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
            });
            Box::new(move |ed| match run {
                Some(Ok(child)) => ed.add_client(s, root, child),
                Some(Err(e)) => ed.lsp.failed.push(format!("{}: {e}", s.name)),
                None => ed.lsp.failed.push(format!("{}: {name} is not installed", s.name)),
            })
        });
    }

    fn add_client(&mut self, s: &'static Server, root: PathBuf, mut child: Child) {
        let id = self.lsp.next;
        self.lsp.next += 1;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { return };
        let (to, from) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for m in from {
                if stdin.write_all(&m).and_then(|_| stdin.flush()).is_err() {
                    return;
                }
            }
        });
        let tx = self.tx.clone();
        std::thread::spawn(move || listen(stdout, id, tx));
        let settings = settings_for(s.name, &root);
        let folder = json!({ "uri": uri(&root), "name": name_of(&root) });
        let init = match s.name {
            "html" => json!({
                "provideFormatter": true, "embeddedLanguages": { "css": true, "javascript": true },
                "configurationSection": ["html", "css", "javascript"],
            }),
            "jsonls" => json!({ "provideFormatter": true }),
            "oxlint" => json!([{ "workspaceUri": uri(&root), "options": {} }]),
            _ => settings.clone(),
        };
        let params = json!({
            "processId": std::process::id(),
            "clientInfo": { "name": "Nib", "version": env!("CARGO_PKG_VERSION") },
            "rootUri": uri(&root), "rootPath": root, "workspaceFolders": [folder],
            "capabilities": capabilities(), "initializationOptions": init,
        });
        let mut c = Client {
            name: s.name,
            root,
            child,
            to,
            caps: Value::Null,
            ready: false,
            settings,
            next: 0,
            waiting: HashMap::new(),
            open: HashMap::new(),
            pull: false,
            pulling: HashMap::new(),
        };
        let started = move |ed: &mut Editor, v: Value| {
            if let Some(c) = ed.lsp.clients.get_mut(&id) {
                c.caps = v["capabilities"].clone();
                c.pull = c.can("diagnosticProvider");
                c.ready = true;
                c.notify("initialized", json!({}));
                c.notify("workspace/didChangeConfiguration", json!({ "settings": c.settings }));
            }
            let shown: Vec<BufId> = ed.bufs.values().filter(|b| b.is_file() && b.used > 0).map(|b| b.id).collect();
            for b in shown {
                ed.did_open(id, b);
            }
        };
        c.request("initialize", params, Box::new(started));
        self.lsp.clients.insert(id, c);
    }

    fn did_open(&mut self, client: usize, id: BufId) {
        let Some(b) = self.bufs.get(&id) else { return };
        let (Some(path), kind) = (b.path.clone(), b.kind.lsp) else { return };
        let Some(c) = self.lsp.clients.get_mut(&client).filter(|c| c.ready && !c.open.contains_key(&id)) else {
            return;
        };
        let fits = SERVERS.iter().any(|s| s.name == c.name && s.kinds.contains(&kind));
        if !fits || !path.starts_with(&c.root) {
            return;
        }
        // Edits that wait for a flush are in this text already.
        c.open.insert(id, 1);
        c.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri(&path), "languageId": kind, "version": 1, "text": b.text.text() } }),
        );
        self.lsp.due = Some(Instant::now());
    }

    pub fn lsp_close(&mut self, id: BufId) {
        let Some(path) = self.bufs.get(&id).and_then(|b| b.path.clone()) else { return };
        for c in self.lsp.clients.values_mut() {
            if c.open.remove(&id).is_some() {
                c.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri(&path) } }));
            }
        }
        if let Some(b) = self.bufs.get_mut(&id) {
            b.diags.clear();
        }
    }

    pub fn lsp_saved(&mut self, id: BufId) {
        self.lsp_flush();
        let Some(path) = self.bufs.get(&id).and_then(|b| b.path.clone()) else { return };
        for c in self.lsp.clients.values().filter(|c| c.ready && path.starts_with(&c.root)) {
            if c.open.contains_key(&id) {
                c.notify("textDocument/didSave", json!({ "textDocument": { "uri": uri(&path) } }));
            }
            c.notify("workspace/didChangeWatchedFiles", json!({ "changes": [{ "uri": uri(&path), "type": 2 }] }));
        }
        self.lsp.due = Some(Instant::now());
    }

    /// Sends the edits of all files, and asks for new diagnostics once the text rests.
    pub fn lsp_flush(&mut self) {
        let typing = matches!(self.mode, Mode::Insert | Mode::Replace);
        for b in self.bufs.values_mut() {
            if b.unsent.is_empty() {
                continue;
            }
            let edits = std::mem::take(&mut b.unsent);
            let Some(path) = &b.path else { continue };
            let mut text = None;
            for c in self.lsp.clients.values_mut() {
                let Some(v) = c.open.get_mut(&b.id) else { continue };
                *v += 1;
                let version = *v;
                let sync = &c.caps["textDocumentSync"];
                let kind = sync["change"].as_u64().or(sync.as_u64()).unwrap_or(1);
                let changes: Value = if kind == 2 && edits.len() < 200 {
                    let part = |(e, from): &(crate::text::Edit, usize)| {
                        let tail = e.old.rsplit('\n').next().unwrap_or("");
                        let units = tail.encode_utf16().count();
                        let to = if e.old_end.line == e.start.line { from + units } else { units };
                        json!({
                            "range": {
                                "start": { "line": e.start.line, "character": from },
                                "end": { "line": e.old_end.line, "character": to },
                            },
                            "text": e.new,
                        })
                    };
                    edits.iter().map(part).collect()
                } else {
                    json!([{ "text": text.get_or_insert_with(|| b.text.text()) }])
                };
                c.notify(
                    "textDocument/didChange",
                    json!({ "textDocument": { "uri": uri(path), "version": version }, "contentChanges": changes }),
                );
            }
            self.lsp.due = Some(Instant::now() + Duration::from_millis(200));
        }
        if typing {
            return;
        }
        for (c, id, d) in std::mem::take(&mut self.lsp.later) {
            self.set_diags(c, id, d);
        }
        if self.lsp.due.is_some_and(|d| Instant::now() >= d) {
            self.lsp.due = None;
            self.pull_diagnostics();
            self.ask_hints();
        }
    }

    fn pull_diagnostics(&mut self) {
        let shown: HashSet<BufId> = self.wins.values().map(|w| w.buf).collect();
        for id in shown {
            let Some(path) = self.bufs.get(&id).filter(|b| b.is_file()).and_then(|b| b.path.clone()) else { continue };
            for (cid, c) in self.lsp.clients.iter_mut().filter(|(_, c)| c.pull && c.open.contains_key(&id)) {
                let cid = *cid;
                if let Some(old) = c.pulling.remove(&id) {
                    c.waiting.remove(&old);
                    c.notify("$/cancelRequest", json!({ "id": old }));
                }
                let got = move |ed: &mut Editor, v: Value| {
                    if let Some(c) = ed.lsp.clients.get_mut(&cid) {
                        c.pulling.remove(&id);
                    }
                    if let (Some(items), Some(b)) = (v["items"].as_array(), ed.bufs.get(&id)) {
                        let d = items.iter().map(|d| diag_of(d, &b.text)).collect();
                        ed.set_diags(cid, id, d);
                    }
                };
                let params = json!({ "textDocument": { "uri": uri(&path) } });
                let n = c.request("textDocument/diagnostic", params, Box::new(got));
                c.pulling.insert(id, n);
            }
        }
    }

    /// Diagnostics do not change while typing. They would jump under the cursor.
    fn set_diags(&mut self, client: usize, id: BufId, d: Vec<Diag>) {
        if matches!(self.mode, Mode::Insert | Mode::Replace) {
            self.lsp.later.retain(|l| (l.0, l.1) != (client, id));
            self.lsp.later.push((client, id, d));
            return;
        }
        if let Some(b) = self.bufs.get_mut(&id) {
            b.diags.insert(client, d);
            self.dirty = true;
        }
    }

    // ---- messages from servers

    pub fn lsp_message(&mut self, id: usize, m: Value) {
        let Some(c) = self.lsp.clients.get_mut(&id) else { return };
        let Some(method) = m["method"].as_str() else {
            let then = m["id"].as_i64().and_then(|n| c.waiting.remove(&n));
            if let Some(f) = then {
                f(self, m["result"].clone());
                self.dirty = true;
            }
            return;
        };
        let p = &m["params"];
        if m.get("id").is_some() {
            let result = match method {
                "workspace/configuration" => {
                    let items = p["items"].as_array().cloned().unwrap_or_default();
                    items.iter().map(|i| c.config(i["section"].as_str().unwrap_or(""))).collect()
                }
                "workspace/workspaceFolders" => json!([{ "uri": uri(&c.root), "name": name_of(&c.root) }]),
                "client/registerCapability" => {
                    for r in p["registrations"].as_array().into_iter().flatten() {
                        c.pull |= r["method"] == "textDocument/diagnostic";
                    }
                    if c.pull {
                        self.lsp.due = Some(Instant::now());
                    }
                    Value::Null
                }
                "workspace/diagnostic/refresh" => {
                    self.lsp.due = Some(Instant::now());
                    Value::Null
                }
                "workspace/applyEdit" => {
                    let ok = self.apply_edit(&p["edit"].clone());
                    json!({ "applied": ok })
                }
                "eslint/confirmESLintExecution" => json!(4),
                "eslint/openDoc" | "eslint/probeFailed" | "eslint/noLibrary" => json!({}),
                "window/showDocument" => {
                    if p["external"] == true {
                        crate::normal::open_outside(p["uri"].as_str().unwrap_or(""));
                    }
                    json!({ "success": true })
                }
                _ => Value::Null,
            };
            if let Some(c) = self.lsp.clients.get(&id) {
                c.send(json!({ "jsonrpc": "2.0", "id": m["id"], "result": result }));
            }
            return;
        }
        match method {
            "textDocument/publishDiagnostics" => {
                let Some(path) = p["uri"].as_str().and_then(from_uri) else { return };
                let Some(b) = self.find_buffer(&path).and_then(|b| self.bufs.get(&b)) else { return };
                let id2 = b.id;
                let d = p["diagnostics"].as_array().into_iter().flatten().map(|d| diag_of(d, &b.text)).collect();
                self.set_diags(id, id2, d);
            }
            "$/progress" => {
                let key = (id, p["token"].to_string());
                let v = &p["value"];
                let text = |s: &str| v[s].as_str().unwrap_or("").to_string();
                match v["kind"].as_str() {
                    Some("begin") => {
                        let s = format!("{}  {} {}", c.name, text("title"), text("message"));
                        self.lsp.progress.insert(key, s);
                    }
                    Some("report") => {
                        if let Some(old) = self.lsp.progress.get_mut(&key) {
                            let pct = v["percentage"].as_u64().map(|n| format!(" {n}%")).unwrap_or_default();
                            let title = old.split(" ·").next().unwrap_or("").to_string();
                            *old = format!("{} ·{pct} {}", title.trim_end(), text("message"));
                        }
                    }
                    _ => drop(self.lsp.progress.remove(&key)),
                }
                self.dirty = true;
            }
            "window/showMessage" => {
                let s = format!("{}: {}", c.name, p["message"].as_str().unwrap_or(""));
                match p["type"].as_u64() {
                    Some(1) => self.error(s),
                    Some(2) => self.warn(s),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn lsp_gone(&mut self, id: usize) {
        let Some(mut c) = self.lsp.clients.remove(&id) else { return };
        let _ = c.child.wait();
        self.lsp.progress.retain(|k, _| k.0 != id);
        for b in self.bufs.values_mut() {
            b.diags.remove(&id);
        }
        self.lsp.failed.push(format!("{}: it stopped", c.name));
        // A server that never answered is not set up here, like the empty `rust-analyzer` of rustup.
        if !c.ready {
            return;
        }
        self.warn(format!("{} stopped. :LspRestart starts it again", c.name));
    }

    pub fn lsp_restart(&mut self) {
        self.lsp_stop();
        self.lsp = Lsp { next: self.lsp.next, ..Lsp::default() };
        let ids: Vec<BufId> = self.bufs.values().filter(|b| b.used > 0).map(|b| b.id).collect();
        for id in ids {
            if let Some(b) = self.bufs.get_mut(&id) {
                b.diags.clear();
            }
            self.lsp_open(id);
        }
    }

    pub fn lsp_stop(&mut self) {
        for c in self.lsp.clients.values_mut() {
            let _ = c.child.kill();
            let _ = c.child.wait();
        }
        self.lsp.clients.clear();
    }

    pub fn lsp_info(&mut self) {
        let mut rows: Vec<String> = self
            .lsp
            .clients
            .values()
            .map(|c| {
                let state = if c.ready { "runs" } else { "starts" };
                format!("{:<16}{state}  {}  {} files", c.name, crate::settings::tilde(&c.root), c.open.len())
            })
            .collect();
        rows.extend(self.lsp.failed.iter().cloned());
        self.show_text("Language servers", &rows.join("\n"));
    }

    // ---- asking

    /// The clients that have a file open and can do something.
    pub fn clients_for(&self, id: BufId, can: &str) -> Vec<usize> {
        let ok = |c: &Client| c.open.contains_key(&id) && c.can(can);
        self.lsp.clients.iter().filter(|(_, c)| ok(c)).map(|(i, _)| *i).collect()
    }

    pub fn lsp_place(&self, id: BufId, p: Pos) -> Value {
        let b = &self.bufs[&id];
        let path = b.path.clone().unwrap_or_default();
        json!({ "textDocument": { "uri": uri(&path) }, "position": at(p, &b.text) })
    }

    pub fn ask_server(
        &mut self,
        client: usize,
        method: &str,
        params: Value,
        then: impl FnOnce(&mut Editor, Value) + 'static,
    ) {
        self.lsp_flush();
        if let Some(c) = self.lsp.clients.get_mut(&client) {
            c.request(method, params, Box::new(then));
        }
    }

    /// Asks every server that can and gives all answers at once. Nothing happens when the text changed since.
    fn ask_all(
        &mut self,
        can: &str,
        method: &str,
        params: Value,
        then: impl FnOnce(&mut Editor, Vec<Value>) + 'static,
    ) -> bool {
        let id = self.buf_id();
        let clients = self.clients_for(id, can);
        if clients.is_empty() {
            return false;
        }
        struct Wait<F> {
            left: usize,
            got: Vec<Value>,
            then: Option<F>,
        }
        let version = self.buf().version;
        let wait =
            std::rc::Rc::new(std::cell::RefCell::new(Wait { left: clients.len(), got: Vec::new(), then: Some(then) }));
        for c in clients {
            let wait = wait.clone();
            self.ask_server(c, method, params.clone(), move |ed, v| {
                let mut w = wait.borrow_mut();
                w.left -= 1;
                if !v.is_null() {
                    w.got.push(v);
                }
                if w.left > 0 {
                    return;
                }
                let (got, then) = (std::mem::take(&mut w.got), w.then.take());
                drop(w);
                let same = ed.buf_id() == id && ed.buf().version == version;
                if let Some(f) = then.filter(|_| same) {
                    f(ed, got);
                }
            });
        }
        true
    }

    fn no_server(&mut self, what: &str) {
        self.say(format!("No language server for {what} here"));
    }

    pub fn lsp_hover(&mut self) {
        let (id, p) = (self.buf_id(), self.cur());
        let params = self.lsp_place(id, p);
        let ok = self.ask_all("hoverProvider", "textDocument/hover", params, |ed, v| {
            let text: Vec<String> =
                v.iter().map(|v| markdown(&v["contents"])).filter(|s| !s.trim().is_empty()).collect();
            if text.is_empty() {
                return ed.say("No documentation");
            }
            ed.show_docs("", &text.join("\n\n---\n\n"));
        });
        if !ok {
            self.no_server("documentation");
        }
    }

    pub fn show_docs(&mut self, title: &str, text: &str) {
        self.float = Some(Float {
            title: title.into(),
            lines: text.lines().map(|l| (l.trim_end().to_string(), Style::fg(self.theme.text))).collect(),
            markdown: true,
            top: 0,
        });
    }

    pub fn lsp_signature(&mut self) {
        let (id, p) = (self.buf_id(), self.cur());
        let params = self.lsp_place(id, p);
        self.ask_all("signatureHelpProvider", "textDocument/signatureHelp", params, |ed, v| {
            let Some(h) = v.iter().find(|h| h["signatures"].as_array().is_some_and(|s| !s.is_empty())) else { return };
            let s = &h["signatures"][h["activeSignature"].as_u64().unwrap_or(0) as usize];
            let label = s["label"].as_str().unwrap_or("");
            let n = s["activeParameter"].as_u64().or(h["activeParameter"].as_u64()).unwrap_or(0) as usize;
            let part = &s["parameters"][n]["label"];
            let part = match (part.as_str(), part.as_array()) {
                (Some(p), _) => p.to_string(),
                (_, Some(r)) => {
                    let u = |i: usize| from_utf16(label, r[i].as_u64().unwrap_or(0) as usize);
                    label[u(0)..u(1)].to_string()
                }
                _ => String::new(),
            };
            let docs = markdown(&s["documentation"]);
            let mut text = label.to_string();
            if !part.is_empty() {
                text += &format!("\n→ {part}");
            }
            if !docs.is_empty() {
                text += &format!("\n\n{docs}");
            }
            ed.show_docs("", &text);
        });
    }

    fn items_of(&mut self, v: &[Value]) -> Vec<ListItem> {
        let mut out: Vec<ListItem> = Vec::new();
        let mut texts: HashMap<PathBuf, Text> = HashMap::new();
        for l in v
            .iter()
            .flat_map(|v| if v.is_array() { v.as_array().cloned().unwrap_or_default() } else { vec![v.clone()] })
        {
            let (u, r) = match l["targetUri"].as_str() {
                Some(u) => (u, &l["targetSelectionRange"]),
                None => (l["uri"].as_str().unwrap_or(""), &l["range"]),
            };
            let Some(path) = from_uri(u) else { continue };
            let t = texts.entry(path.clone()).or_insert_with(|| match self.find_buffer(&path) {
                Some(b) => self.bufs[&b].text.clone(),
                None => Text::new(&std::fs::read_to_string(&path).unwrap_or_default()),
            });
            let p = range_of(r, t).0;
            if !out.iter().any(|o| o.path == path && o.at == p) {
                out.push(ListItem { text: t.line(p.line).trim().to_string(), path, at: p, severity: 0 });
            }
        }
        out
    }

    pub fn lsp_goto(&mut self, method: &'static str) {
        let what = method.rsplit('/').next().unwrap_or("");
        let (id, p) = (self.buf_id(), self.cur());
        let mut params = self.lsp_place(id, p);
        if what == "references" {
            params["context"] = json!({ "includeDeclaration": true });
        }
        let ok = self.ask_all(&format!("{what}Provider"), method, params, move |ed, v| {
            let mut items = ed.items_of(&v);
            // The place itself is no answer.
            let here = (ed.buf().path.clone(), ed.cur().line);
            if items.len() > 1 && what != "references" {
                items.retain(|i| (Some(&i.path), i.at.line) != (here.0.as_ref(), here.1));
            }
            match items.len() {
                0 => ed.say(format!("No {what} found")),
                1 => {
                    let i = items.remove(0);
                    ed.push_jump();
                    if ed.open(&i.path) {
                        let b = ed.buf_id();
                        ed.go(b, i.at);
                    }
                }
                _ => ed.pick_places(what, items),
            }
        });
        if !ok {
            self.no_server(what);
        }
    }

    pub fn lsp_rename(&mut self, name: &str) {
        let (id, p) = (self.buf_id(), self.cur());
        let Some(c) = self.clients_for(id, "renameProvider").first().copied() else { return self.no_server("rename") };
        let mut params = self.lsp_place(id, p);
        params["newName"] = json!(name);
        self.ask_server(c, "textDocument/rename", params, |ed, v| {
            if v.is_null() {
                return ed.error("This cannot be renamed".into());
            }
            ed.apply_edit(&v);
        });
    }

    pub fn lsp_code_action(&mut self) {
        let id = self.buf_id();
        let (a, b) = match self.visual_span() {
            Some(s) => (s.a, s.b),
            None => (self.cur(), self.cur()),
        };
        self.leave_visual();
        let buf = self.buf();
        let hit = |d: &&Diag| d.start.line <= b.line && d.end.line >= a.line;
        let diags: Vec<(usize, Vec<Value>)> =
            buf.diags.iter().map(|(c, v)| (*c, v.iter().filter(hit).map(|d| d.raw.clone()).collect())).collect();
        let range = json!({ "start": at(a, &buf.text), "end": at(b, &buf.text) });
        let doc = self.lsp_place(id, a)["textDocument"].clone();
        let clients = self.clients_for(id, "codeActionProvider");
        if clients.is_empty() {
            return self.no_server("code actions");
        }
        let left = std::rc::Rc::new(std::cell::RefCell::new((clients.len(), Vec::<(usize, Value)>::new())));
        for c in clients {
            let own = diags.iter().find(|d| d.0 == c).map(|d| d.1.clone()).unwrap_or_default();
            let params =
                json!({ "textDocument": doc, "range": range, "context": { "diagnostics": own, "triggerKind": 1 } });
            let left = left.clone();
            self.ask_server(c, "textDocument/codeAction", params, move |ed, v| {
                let mut l = left.borrow_mut();
                l.0 -= 1;
                l.1.extend(
                    v.as_array().into_iter().flatten().filter(|a| a["disabled"].is_null()).map(|a| (c, a.clone())),
                );
                if l.0 > 0 {
                    return;
                }
                let mut all = std::mem::take(&mut l.1);
                drop(l);
                if all.is_empty() {
                    return ed.say("No code actions here");
                }
                all.sort_by_key(|a| a.1["isPreferred"] != true);
                let rows = all.iter().map(|(c, a)| {
                    let name = ed.lsp.clients.get(c).map_or("", |c| c.name);
                    Item { text: a["title"].as_str().unwrap_or("").into(), note: name.into(), ..Item::default() }
                });
                let rows = rows.collect();
                ed.choose("Code actions", rows, move |ed, i| {
                    let (c, a) = all[i].clone();
                    ed.run_action(c, a);
                });
            });
        }
    }

    fn run_action(&mut self, client: usize, a: Value) {
        let resolves =
            self.lsp.clients.get(&client).is_some_and(|c| c.caps["codeActionProvider"]["resolveProvider"] == true);
        if a["edit"].is_null() && a["command"].is_null() && resolves {
            return self.ask_server(client, "codeAction/resolve", a, move |ed, v| ed.finish_action(client, &v));
        }
        self.finish_action(client, &a);
    }

    fn finish_action(&mut self, client: usize, a: &Value) {
        if !a["edit"].is_null() {
            self.apply_edit(&a["edit"]);
        }
        // An old-style command has its name right there, a new one is in an object.
        let cmd = if a["command"].is_string() { a } else { &a["command"] };
        if cmd["command"].is_string() {
            let params = json!({ "command": cmd["command"], "arguments": cmd["arguments"] });
            self.ask_server(client, "workspace/executeCommand", params, |_, _| {});
        }
    }

    /// Changes files as a server asked. Files that are not open are saved right away.
    pub fn apply_edit(&mut self, e: &Value) -> bool {
        let mut parts: Vec<(PathBuf, Vec<Value>)> = Vec::new();
        for (u, v) in e["changes"].as_object().into_iter().flatten() {
            if let (Some(p), Some(v)) = (from_uri(u), v.as_array()) {
                parts.push((p, v.clone()));
            }
        }
        for c in e["documentChanges"].as_array().into_iter().flatten() {
            let path = |k: &str| c[k].as_str().and_then(from_uri);
            match c["kind"].as_str() {
                Some("create") => {
                    if let Some(p) = path("uri").filter(|p| !p.exists()) {
                        let _ = crate::buffer::write_file(&p, b"");
                    }
                }
                Some("rename") => {
                    if let (Some(a), Some(b)) = (path("oldUri"), path("newUri"))
                        && !b.exists()
                    {
                        let _ = std::fs::rename(a, b);
                    }
                }
                Some(_) => {}
                None => {
                    if let (Some(p), Some(v)) =
                        (c["textDocument"]["uri"].as_str().and_then(from_uri), c["edits"].as_array())
                    {
                        parts.push((p, v.clone()));
                    }
                }
            }
        }
        let n = parts.len();
        for (path, edits) in parts {
            let Some(id) = self.load(&path) else { continue };
            let shown = self.wins.values().any(|w| w.buf == id);
            let new = with_edits(&self.bufs[&id].text, &edits);
            self.set_text(id, &new.lines);
            if let Some(b) = self.bufs.get_mut(&id) {
                b.commit();
            }
            if !shown {
                self.write(id, false);
            }
        }
        if n > 1 {
            self.say(format!("Changed {n} files"));
        }
        n > 0
    }

    /// Applies edits from a completion or a formatter to one file.
    pub fn apply_text_edits(&mut self, id: BufId, edits: &[Value]) {
        if edits.is_empty() || !self.bufs.contains_key(&id) {
            return;
        }
        let new = with_edits(&self.bufs[&id].text, edits);
        self.set_text(id, &new.lines);
    }

    pub fn lsp_format(&mut self, id: BufId, then: impl FnOnce(&mut Editor) + 'static) -> bool {
        let Some(c) = self.clients_for(id, "documentFormattingProvider").first().copied() else { return false };
        let b = &self.bufs[&id];
        let version = b.version;
        let mut params = self.lsp_place(id, Pos::default());
        params["options"] = json!({ "tabSize": b.width, "insertSpaces": !b.tabs });
        self.ask_server(c, "textDocument/formatting", params, move |ed, v| {
            if ed.bufs.get(&id).is_some_and(|b| b.version == version)
                && let Some(e) = v.as_array()
            {
                ed.apply_text_edits(id, e);
                if let Some(b) = ed.bufs.get_mut(&id) {
                    b.commit();
                }
                then(ed);
            }
        });
        true
    }

    /// Marks the other uses of the name under the cursor.
    pub fn lsp_highlight(&mut self) {
        let (id, p, v) = (self.buf_id(), self.cur(), self.buf().version);
        if self.lsp.marks_at == Some((id, v, p)) {
            return;
        }
        self.lsp.marks_at = Some((id, v, p));
        self.lsp.marks.clear();
        let Some(c) = self.clients_for(id, "documentHighlightProvider").first().copied() else { return };
        let params = self.lsp_place(id, p);
        self.ask_server(c, "textDocument/documentHighlight", params, move |ed, r| {
            if ed.lsp.marks_at == Some((id, v, p)) && ed.buf_id() == id && ed.cur() == p {
                let t = &ed.bufs[&id].text;
                let all = r.as_array().into_iter().flatten().map(|h| range_of(&h["range"], t));
                ed.lsp.marks = all.map(|(a, b)| (id, a, b)).collect();
            }
        });
    }

    fn ask_hints(&mut self) {
        if !self.settings.inlay_hints {
            return;
        }
        let id = self.buf_id();
        let Some(c) = self.clients_for(id, "inlayHintProvider").first().copied() else { return };
        let b = &self.bufs[&id];
        let version = b.version;
        let mut params = self.lsp_place(id, Pos::default());
        params["range"] = json!({ "start": { "line": 0, "character": 0 }, "end": at(b.text.end(), &b.text) });
        self.ask_server(c, "textDocument/inlayHint", params, move |ed, v| {
            let Some(b) = ed.bufs.get(&id).filter(|b| b.version == version) else { return };
            let hint = |h: &Value| {
                let label = match &h["label"] {
                    Value::Array(a) => a.iter().filter_map(|p| p["value"].as_str()).collect(),
                    l => l.as_str().unwrap_or("").to_string(),
                };
                let pad = |k: &str| if h[k] == true { " " } else { "" };
                (pos_of(&h["position"], &b.text), format!("{}{label}{}", pad("paddingLeft"), pad("paddingRight")))
            };
            let all = v.as_array().into_iter().flatten().map(hint).collect();
            ed.lsp.hints.insert(id, (version, all));
        });
    }

    pub fn ask_hints_soon(&mut self) {
        self.lsp.due = Some(Instant::now());
    }

    pub fn lsp_symbols(&mut self, _all: bool) {
        let id = self.buf_id();
        let doc = self.lsp_place(id, Pos::default())["textDocument"].clone();
        let ok = self.ask_all(
            "documentSymbolProvider",
            "textDocument/documentSymbol",
            json!({ "textDocument": doc }),
            move |ed, v| {
                fn walk(v: &Value, t: &Text, path: &Path, depth: usize, out: &mut Vec<ListItem>) {
                    for s in v.as_array().into_iter().flatten() {
                        let r =
                            if s["selectionRange"].is_null() { &s["location"]["range"] } else { &s["selectionRange"] };
                        let kind = symbol_kind(s["kind"].as_u64().unwrap_or(0));
                        out.push(ListItem {
                            path: path.to_path_buf(),
                            at: range_of(r, t).0,
                            text: format!("{}{}  {kind}", "  ".repeat(depth), s["name"].as_str().unwrap_or("")),
                            severity: 0,
                        });
                        walk(&s["children"], t, path, depth + 1, out);
                    }
                }
                let mut out = Vec::new();
                let b = ed.buf();
                let path = b.path.clone().unwrap_or_default();
                if let Some(v) = v.first() {
                    walk(v, &b.text, &path, 0, &mut out);
                }
                ed.pick_symbols(out);
            },
        );
        if !ok {
            self.no_server("symbols");
        }
    }

    /// Symbols of the project that fit `query`, for the picker.
    pub fn ask_symbols(&mut self, id: BufId, query: &str, then: impl FnOnce(&mut Editor, Vec<ListItem>) + 'static) {
        let Some(c) = self.clients_for(id, "workspaceSymbolProvider").first().copied() else {
            return self.no_server("project symbols");
        };
        self.ask_server(c, "workspace/symbol", json!({ "query": query }), move |ed, v| {
            let all: Vec<&Value> = v.as_array().into_iter().flatten().take(500).collect();
            let items = all
                .iter()
                .filter_map(|s| {
                    let r = &s["location"]["range"]["start"];
                    Some(ListItem {
                        path: s["location"]["uri"].as_str().and_then(from_uri)?,
                        at: pos(r["line"].as_u64().unwrap_or(0) as usize, 0),
                        text: format!("{}  {}", s["name"].as_str()?, symbol_kind(s["kind"].as_u64().unwrap_or(0))),
                        severity: 0,
                    })
                })
                .collect();
            then(ed, items);
        });
    }

    // ---- diagnostics

    pub fn show_line_diagnostics(&mut self) {
        let line = self.cur().line;
        let th = self.theme;
        let mut v: Vec<&Diag> =
            self.buf().diagnostics().filter(|d| d.start.line <= line && line <= d.end.line).collect();
        v.sort_by_key(|d| (d.severity, d.start));
        let mut lines = Vec::new();
        for (i, d) in v.iter().enumerate() {
            let c = [th.love, th.love, th.gold, th.foam, th.iris][d.severity.min(4) as usize];
            let code = if d.code.is_empty() { String::new() } else { format!(" [{}]", d.code) };
            let from = if d.source.is_empty() { String::new() } else { format!("{}: ", d.source) };
            let n = if v.len() > 1 { format!("{}. ", i + 1) } else { String::new() };
            let text = format!("{n}{from}{}{code}", d.message);
            lines.extend(text.lines().map(|l| (l.to_string(), Style::fg(c))));
        }
        if lines.is_empty() {
            return self.say("No diagnostics on this line");
        }
        self.float = Some(Float { title: "Diagnostics".into(), lines, markdown: false, top: 0 });
    }

    pub fn diagnostic_items(&self, only: Option<BufId>) -> Vec<ListItem> {
        let mut v = Vec::new();
        for b in self.bufs.values().filter(|b| b.role == Role::File && only.is_none_or(|o| o == b.id)) {
            let Some(path) = &b.path else { continue };
            v.extend(b.diagnostics().map(|d| ListItem {
                path: path.clone(),
                at: b.text.clamp(d.start),
                text: d.message.lines().next().unwrap_or("").to_string(),
                severity: d.severity,
            }));
        }
        v.sort_by(|a, b| (&a.path, a.at).cmp(&(&b.path, b.at)));
        v
    }

    pub fn diagnostic_list(&mut self) {
        let items = self.diagnostic_items(Some(self.buf_id()));
        self.show_list("Diagnostics", items);
    }
}

fn symbol_kind(n: u64) -> &'static str {
    const K: [&str; 27] = [
        "",
        "file",
        "module",
        "namespace",
        "package",
        "class",
        "method",
        "property",
        "field",
        "constructor",
        "enum",
        "interface",
        "function",
        "variable",
        "constant",
        "string",
        "number",
        "boolean",
        "array",
        "object",
        "key",
        "null",
        "enum member",
        "struct",
        "event",
        "operator",
        "type parameter",
    ];
    K.get(n as usize).copied().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_edits_apply_from_the_end() {
        let t = Text::new("let ä = a;\nb\n");
        let e = |l: u64, a: u64, l2: u64, b: u64, s: &str| json!({ "range": { "start": { "line": l, "character": a }, "end": { "line": l2, "character": b } }, "newText": s });
        let new = with_edits(&t, &[e(0, 8, 0, 9, "xy"), e(0, 0, 0, 0, "use c;\n"), e(1, 0, 2, 0, "c\n")]);
        assert_eq!(new.lines, ["use c;", "let ä = xy;", "c"]);
        assert_eq!(from_uri(&uri(Path::new("/a b/ä.rs"))).unwrap(), Path::new("/a b/ä.rs"));
    }
}
