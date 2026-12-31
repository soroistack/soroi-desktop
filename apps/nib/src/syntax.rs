//! File types and tree-sitter highlights.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use tree_sitter::{InputEdit, Language, Node, Parser, Point, Query, QueryCursor, StreamingIterator, Tree};

use crate::text::{Edit, Pos, Text};

/// A file type and the names other tools use for it.
pub struct Kind {
    pub name: &'static str,
    exts: &'static [&'static str],
    names: &'static [&'static str],
    /// The grammar that colours it.
    pub grammar: Option<&'static str>,
    /// The language id for language servers.
    pub lsp: &'static str,
    /// The comment around a line: the start and the end.
    pub comment: (&'static str, &'static str),
}

const fn kind(
    name: &'static str,
    exts: &'static [&'static str],
    grammar: Option<&'static str>,
    lsp: &'static str,
    comment: (&'static str, &'static str),
) -> Kind {
    Kind { name, exts, names: &[], grammar, lsp, comment }
}

const SLASH: (&str, &str) = ("// ", "");
const HASH: (&str, &str) = ("# ", "");
const XML: (&str, &str) = ("<!-- ", " -->");
const STAR: (&str, &str) = ("/* ", " */");

#[rustfmt::skip]
pub static KINDS: &[Kind] = &[
    kind("typescript", &["ts", "mts", "cts"], Some("typescript"), "typescript", SLASH),
    kind("typescriptreact", &["tsx"], Some("tsx"), "typescriptreact", SLASH),
    kind("javascript", &["js", "mjs", "cjs"], Some("javascript"), "javascript", SLASH),
    kind("javascriptreact", &["jsx"], Some("javascript"), "javascriptreact", SLASH),
    kind("rust", &["rs"], Some("rust"), "rust", SLASH),
    kind("blade", &["blade.php"], Some("html"), "blade", ("{{-- ", " --}}")),
    kind("php", &["php", "phtml"], Some("php"), "php", SLASH),
    kind("html", &["html", "htm"], Some("html"), "html", XML),
    kind("vue", &["vue"], Some("html"), "vue", XML),
    kind("svelte", &["svelte"], Some("html"), "svelte", XML),
    kind("xml", &["xml", "svg", "xsd", "plist"], Some("html"), "xml", XML),
    kind("css", &["css"], Some("css"), "css", STAR),
    kind("scss", &["scss", "sass"], Some("css"), "scss", SLASH),
    kind("less", &["less"], Some("css"), "less", SLASH),
    kind("jsonc", &["jsonc", "json5", "code-workspace"], Some("json"), "jsonc", SLASH),
    kind("json", &["json", "webmanifest", "map"], Some("json"), "json", SLASH),
    kind("yaml", &["yaml", "yml"], Some("yaml"), "yaml", HASH),
    Kind { names: &["Cargo.lock"], ..kind("toml", &["toml"], Some("toml"), "toml", HASH) },
    kind("lua", &["lua"], Some("lua"), "lua", ("-- ", "")),
    Kind { names: &[".bashrc", ".zshrc", ".profile", "PKGBUILD", ".env"], ..kind("sh", &["sh", "bash", "zsh", "env", "ebuild"], Some("bash"), "shellscript", HASH) },
    kind("python", &["py", "pyi"], Some("python"), "python", HASH),
    kind("c", &["c", "h"], Some("c"), "c", SLASH),
    kind("cpp", &["cpp", "cc", "cxx", "hpp", "hh"], Some("c"), "cpp", SLASH),
    kind("go", &["go"], Some("go"), "go", SLASH),
    kind("markdown", &["md", "markdown", "mdx"], Some("markdown"), "markdown", XML),
    kind("diff", &["diff", "patch"], Some("diff"), "diff", HASH),
    kind("prisma", &["prisma"], None, "prisma", SLASH),
    kind("sql", &["sql"], None, "sql", ("-- ", "")),
    Kind { names: &["Dockerfile", "Containerfile"], ..kind("dockerfile", &["dockerfile"], Some("bash"), "dockerfile", HASH) },
    Kind { names: &["Makefile", "justfile"], ..kind("make", &["mk"], None, "makefile", HASH) },
    Kind { names: &["COMMIT_EDITMSG", "MERGE_MSG", "TAG_EDITMSG"], ..kind("gitcommit", &[], None, "git-commit", HASH) },
    Kind { names: &["git-rebase-todo"], ..kind("gitrebase", &[], None, "git-rebase", HASH) },
    Kind { names: &[".gitignore", ".dockerignore", ".editorconfig", ".gitconfig", "settings"], ..kind("conf", &["conf", "ini", "cfg", "desktop", "service"], None, "ini", HASH) },
    kind("text", &["txt"], None, "plaintext", HASH),
];

pub static PLAIN: &Kind = &KINDS[KINDS.len() - 1];

/// The file type from the name, or from a `#!` line.
pub fn detect(path: Option<&Path>, first: &str) -> &'static Kind {
    let name = path.and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or("");
    if let Some(k) = KINDS.iter().find(|k| k.names.contains(&name)) {
        return k;
    }
    if name.starts_with("Dockerfile.") || name.starts_with(".env.") {
        return by_name(if name.starts_with('D') { "dockerfile" } else { "sh" });
    }
    if let Some(k) = KINDS
        .iter()
        .find(|k| k.exts.iter().any(|e| name.strip_suffix(e).is_some_and(|s| s.len() > 1 && s.ends_with('.'))))
    {
        return k;
    }
    let bang = |s: &str| first.starts_with("#!") && first.contains(s);
    match () {
        _ if bang("node") || bang("bun") || bang("deno") => by_name("javascript"),
        _ if bang("python") => by_name("python"),
        _ if bang("php") => by_name("php"),
        _ if bang("sh") => by_name("sh"),
        _ => PLAIN,
    }
}

pub fn by_name(name: &str) -> &'static Kind {
    let name = match name {
        "ts" => "typescript",
        "tsx" => "typescriptreact",
        "js" => "javascript",
        "jsx" => "javascriptreact",
        "bash" | "shell" | "zsh" | "console" => "sh",
        "rs" => "rust",
        "yml" => "yaml",
        "py" => "python",
        "md" => "markdown",
        n => n,
    };
    KINDS.iter().find(|k| k.name == name).unwrap_or(PLAIN)
}

macro_rules! q {
    ($($n:literal),*) => { &[$(include_str!(concat!("../queries/", $n, ".scm"))),*] };
}

fn grammar(name: &str) -> Option<(Language, &'static [&'static str])> {
    Some(match name {
        "typescript" => (tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), q!["ecma", "typescript"]),
        "tsx" => (tree_sitter_typescript::LANGUAGE_TSX.into(), q!["ecma", "typescript", "jsx"]),
        "javascript" => (tree_sitter_javascript::LANGUAGE.into(), q!["ecma", "jsx", "javascript"]),
        "rust" => (tree_sitter_rust::LANGUAGE.into(), q!["rust"]),
        "php" => (tree_sitter_php::LANGUAGE_PHP.into(), q!["php_only"]),
        "html" => (tree_sitter_html::LANGUAGE.into(), q!["html_tags", "html"]),
        "css" => (tree_sitter_css::LANGUAGE.into(), q!["css"]),
        "json" => (tree_sitter_json::LANGUAGE.into(), q!["json"]),
        "yaml" => (tree_sitter_yaml::LANGUAGE.into(), q!["yaml"]),
        "toml" => (tree_sitter_toml_ng::LANGUAGE.into(), q!["toml"]),
        "lua" => (tree_sitter_lua::LANGUAGE.into(), q!["lua"]),
        "bash" => (tree_sitter_bash::LANGUAGE.into(), q!["bash"]),
        "python" => (tree_sitter_python::LANGUAGE.into(), q!["python"]),
        "c" => (tree_sitter_c::LANGUAGE.into(), q!["c"]),
        "go" => (tree_sitter_go::LANGUAGE.into(), q!["go"]),
        "markdown" => (tree_sitter_md::LANGUAGE.into(), q!["markdown"]),
        "markdown_inline" => (tree_sitter_md::INLINE_LANGUAGE.into(), q!["markdown_inline"]),
        "diff" => (tree_sitter_diff::LANGUAGE.into(), q!["diff"]),
        _ => return None,
    })
}

/// A grammar with its compiled query.
pub struct Lang {
    pub name: &'static str,
    language: Language,
    query: Query,
    /// Per pattern. Higher ones win.
    priority: Vec<i32>,
}

impl Lang {
    fn load(name: &'static str) -> Result<Lang, String> {
        let (language, queries) = grammar(name).ok_or("no grammar")?;
        let query = Query::new(&language, &queries.concat()).map_err(|e| format!("{name}: {e}"))?;
        let priority = (0..query.pattern_count())
            .map(|i| {
                let set = query.property_settings(i).iter().find(|p| &*p.key == "priority");
                set.and_then(|p| p.value.as_deref()?.parse().ok()).unwrap_or(100)
            })
            .collect();
        Ok(Lang { name, language, query, priority })
    }
}

static LANGS: LazyLock<Mutex<HashMap<&'static str, Arc<Lang>>>> = LazyLock::new(Default::default);

/// The compiled grammar when it is ready. Big queries take tens of milliseconds, so `load` runs on a thread.
pub fn ready(name: &str) -> Option<Arc<Lang>> {
    LANGS.lock().ok()?.get(name).cloned()
}

pub fn load(name: &'static str) -> Option<Arc<Lang>> {
    if let Some(l) = ready(name) {
        return Some(l);
    }
    let l = Arc::new(Lang::load(name).ok()?);
    LANGS.lock().ok()?.insert(name, l.clone());
    Some(l)
}

/// The grammars a file type needs, with the ones inside it.
pub fn needed(kind: &Kind) -> Vec<&'static str> {
    let Some(g) = kind.grammar else { return vec![] };
    let mut v = vec![g];
    v.extend_from_slice(match g {
        "php" => &["html", "javascript", "css"][..],
        "html" => &["javascript", "css"],
        "markdown" => &["markdown_inline", "html"],
        _ => &[],
    });
    v
}

/// Files above this size get no colours, so every key stays fast.
const MAX_BYTES: usize = 3_000_000;

pub struct Syntax {
    lang: Arc<Lang>,
    parser: Parser,
    pub tree: Tree,
    /// Colours of the last drawn range, by text version.
    cache: Option<(u64, Range<usize>, Arc<Vec<Row>>)>,
}

/// Capture styles of one line: byte ranges, later ones over earlier ones.
pub type Row = Vec<(Range<usize>, &'static str)>;

fn point(p: Pos) -> Point {
    Point { row: p.line, column: p.col }
}

fn parse(parser: &mut Parser, text: &Text, old: Option<&Tree>) -> Option<Tree> {
    let mut read = |_: usize, p: Point| -> &[u8] {
        let Some(l) = text.lines.get(p.row) else { return b"" };
        if p.column < l.len() {
            &l.as_bytes()[p.column..]
        } else if p.row < text.last() {
            b"\n"
        } else {
            b""
        }
    };
    parser.parse_with_options(&mut read, old, None)
}

impl Syntax {
    pub fn new(kind: &Kind, text: &Text) -> Option<Syntax> {
        let lang = ready(kind.grammar?)?;
        if text.lines.iter().map(|l| l.len() + 1).sum::<usize>() > MAX_BYTES {
            return None;
        }
        let mut parser = Parser::new();
        parser.set_language(&lang.language).ok()?;
        let tree = parse(&mut parser, text, None)?;
        Some(Syntax { lang, parser, tree, cache: None })
    }

    pub fn grammar(&self) -> &'static str {
        self.lang.name
    }

    /// Tells the tree about an edit. `text` is the text after it.
    pub fn edit(&mut self, e: &Edit, text: &Text) {
        let start: usize = text.lines[..e.start.line].iter().map(|l| l.len() + 1).sum::<usize>() + e.start.col;
        self.tree.edit(&InputEdit {
            start_byte: start,
            old_end_byte: start + e.old.len(),
            new_end_byte: start + e.new.len(),
            start_position: point(e.start),
            old_end_position: point(e.old_end),
            new_end_position: point(e.new_end),
        });
    }

    pub fn reparse(&mut self, text: &Text) {
        if let Some(t) = parse(&mut self.parser, text, Some(&self.tree)) {
            self.tree = t;
        }
    }

    /// The captures of the lines in `range`.
    pub fn rows(&mut self, text: &Text, version: u64, range: Range<usize>) -> Arc<Vec<Row>> {
        if let Some((v, r, rows)) = &self.cache
            && *v == version
            && *r == range
        {
            return rows.clone();
        }
        let mut rows: Vec<Row> = vec![Vec::new(); range.len()];
        paint(&self.lang, self.tree.root_node(), text, &range, &mut rows);
        for (lang, nodes) in inside(self.lang.name, self.tree.root_node(), text, &range) {
            inject(&lang, &nodes, text, &range, &mut rows, 0);
        }
        let rows = Arc::new(rows);
        self.cache = Some((version, range, rows.clone()));
        rows
    }
}

/// Reads a node's text for the query predicates.
struct Source<'a>(&'a Text);

impl<'a> tree_sitter::TextProvider<Vec<u8>> for Source<'a> {
    type I = std::iter::Once<Vec<u8>>;
    fn text(&mut self, node: Node) -> Self::I {
        std::iter::once(node_text(self.0, node, 400).into_bytes())
    }
}

pub fn node_text(text: &Text, node: Node, max: usize) -> String {
    let (a, b) = (node.start_position(), node.end_position());
    let end = text.clamp(Pos { line: b.row, col: b.column });
    let end = if node.end_byte() - node.start_byte() > max {
        end.min(text.clamp(Pos { line: a.row, col: a.column + max }))
    } else {
        end
    };
    let start = text.clamp(Pos { line: a.row, col: a.column });
    text.slice(start, end.max(start))
}

fn paint(lang: &Lang, root: Node, text: &Text, range: &Range<usize>, rows: &mut [Row]) {
    let mut cursor = QueryCursor::new();
    cursor.set_point_range(Point::new(range.start, 0)..Point::new(range.end, 0));
    let names = lang.query.capture_names();
    let mut found: Vec<(i32, Point, Point, &str)> = Vec::new();
    let mut caps = cursor.captures(&lang.query, root, Source(text));
    while let Some((m, i)) = caps.next() {
        let c = m.captures()[*i];
        let name = names[c.index as usize];
        if name.starts_with('_') || matches!(name, "spell" | "nospell" | "none" | "conceal" | "error") {
            continue;
        }
        found.push((lang.priority[m.pattern_index], c.node.start_position(), c.node.end_position(), name));
    }
    found.sort_by_key(|f| f.0);
    for (_, a, b, name) in found {
        // Capture names live as long as the grammar, which is never dropped. The table maps them to fixed names.
        let Some(name) = fixed(name) else { continue };
        for row in a.row.max(range.start)..=b.row.min(range.end.saturating_sub(1)) {
            let from = if row == a.row { a.column } else { 0 };
            let to = if row == b.row { b.column } else { text.line(row).len() };
            if from < to {
                rows[row - range.start].push((from..to, name));
            }
        }
    }
}

/// Interns a capture name.
fn fixed(name: &str) -> Option<&'static str> {
    static NAMES: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(Default::default);
    let mut names = NAMES.lock().ok()?;
    if let Some(n) = names.get(name) {
        return Some(n);
    }
    let n: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(name.to_string(), n);
    Some(n)
}

/// The parts of another language in the lines of `range`: scripts, styles, HTML in PHP and fenced code.
fn inside<'t>(name: &str, root: Node<'t>, text: &Text, range: &Range<usize>) -> Vec<(Arc<Lang>, Vec<Node<'t>>)> {
    let mut out: Vec<(Arc<Lang>, Vec<Node<'t>>)> = Vec::new();
    if !matches!(name, "php" | "html" | "markdown") {
        return out;
    }
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.end_position().row < range.start || n.start_position().row >= range.end {
            continue;
        }
        let parent = n.parent().map_or("", |p| p.kind());
        let lang = match (name, n.kind()) {
            ("php", "text") => Some("html"),
            ("html", "raw_text") if parent == "script_element" => Some("javascript"),
            ("html", "raw_text") if parent == "style_element" => Some("css"),
            ("markdown", "inline" | "pipe_table_cell") => Some("markdown_inline"),
            ("markdown", "html_block") => Some("html"),
            ("markdown", "code_fence_content") => {
                let mut c = n.parent().map(|p| p.walk());
                let info = c.as_mut().and_then(|c| {
                    let p = n.parent()?;
                    p.children(c).find(|k| k.kind() == "info_string").map(|k| node_text(text, k, 40))
                });
                info.and_then(|i| by_name(i.split([' ', '{', ',']).next().unwrap_or("")).grammar)
            }
            ("markdown", "minus_metadata") => Some("yaml"),
            _ => None,
        };
        if let Some(l) = lang {
            let Some(l) = load(l) else { continue };
            // Text around PHP blocks is one document. Other parts stand alone.
            match out.iter_mut().find(|(o, _)| name == "php" && o.name == l.name) {
                Some((_, nodes)) => nodes.push(n),
                None => out.push((l, vec![n])),
            }
            continue;
        }
        let mut c = n.walk();
        let kids: Vec<Node> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    out
}

fn inject(lang: &Arc<Lang>, nodes: &[Node], text: &Text, range: &Range<usize>, rows: &mut [Row], depth: usize) {
    let mut parser = Parser::new();
    let mut ranges: Vec<_> = nodes.iter().map(|n| n.range()).collect();
    ranges.sort_by_key(|r| r.start_byte);
    if parser.set_language(&lang.language).is_err() || parser.set_included_ranges(&ranges).is_err() {
        return;
    }
    let Some(tree) = parse(&mut parser, text, None) else { return };
    paint(lang, tree.root_node(), text, range, rows);
    if depth == 0 {
        for (l, n) in inside(lang.name, tree.root_node(), text, range) {
            inject(&l, &n, text, range, rows, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_grammar_loads_with_its_query() {
        let mut bad = Vec::new();
        for g in KINDS.iter().flat_map(needed) {
            bad.extend(Lang::load(g).err());
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn colours_follow_an_edit_and_reach_into_other_languages() {
        let k = by_name("typescriptreact");
        needed(k).into_iter().for_each(|g| drop(load(g)));
        let mut text = Text::new("const a = 1\nfunction b() {}\n");
        let mut s = Syntax::new(k, &text).unwrap();
        let e = text.replace(Pos { line: 0, col: 0 }, Pos { line: 0, col: 0 }, "let z = 'x'\n");
        s.edit(&e, &text);
        s.reparse(&text);
        let rows = s.rows(&text, 1, 0..3);
        assert!(rows[0].iter().any(|(r, n)| *r == (8..11) && *n == "string"));
        assert!(rows[2].iter().any(|(r, n)| *r == (0..8) && n.starts_with("keyword")));

        let k = by_name("markdown");
        needed(k).into_iter().for_each(|g| drop(load(g)));
        let text = Text::new("# Title\n\n```rust\nfn main() {}\n```\n");
        let mut s = Syntax::new(k, &text).unwrap();
        let rows = s.rows(&text, 1, 0..5);
        assert!(rows[3].iter().any(|(r, n)| *r == (0..2) && n.starts_with("keyword")));
    }
}
