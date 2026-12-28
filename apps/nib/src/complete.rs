//! Completion while typing, and snippets.

use nucleo_matcher::pattern::{Atom, AtomKind, CaseMatching, Normalization};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde_json::{Value, json};

use crate::buffer::BufId;
use crate::editor::{Editor, Mode};
use crate::key::{Input, Key};
use crate::lsp::{markdown, range_of};
use crate::text::{Pos, char_at, indent_of, pos, prev_col};

pub struct Item {
    pub label: String,
    /// Text after the label: a signature or a module.
    pub detail: String,
    pub kind: &'static str,
    filter: String,
    sort: String,
    insert: String,
    snippet: bool,
    /// The columns it replaces.
    from: usize,
    to: usize,
    source: usize,
    raw: Value,
    pub docs: Option<String>,
}

impl Item {
    /// What stands in the text while the item is selected. A snippet shows only its first word.
    fn word(&self) -> &str {
        let s = self.insert.lines().next().unwrap_or("");
        let s = if self.snippet { s.split(['(', '{', '[', '<', '$', ' ']).next().unwrap_or("") } else { s };
        if s.is_empty() { &self.label } else { s }
    }
}

pub struct Completion {
    pub items: Vec<Item>,
    /// The items that fit, best first.
    pub shown: Vec<usize>,
    pub at: usize,
    pub top: usize,
    /// Where the typed word starts.
    pub start: Pos,
    /// Servers that want to be asked again with every character.
    partial: Vec<usize>,
    pub scroll: usize,
    /// `C-n` put the selected word into the text: where it starts and what stood there before.
    walked: Option<(Pos, String)>,
}

pub struct Snippet {
    pub buf: BufId,
    /// The places of each stop. The first one leads, the others copy it.
    pub stops: Vec<Vec<(Pos, Pos)>>,
    pub at: usize,
    /// The next typed character replaces the text in the stop.
    pub fresh: bool,
}

/// Sources that are no language server.
const PATHS: usize = usize::MAX;
const WORDS: usize = usize::MAX - 1;

const KINDS: [&str; 26] = [
    "",
    "Text",
    "Method",
    "Function",
    "Constructor",
    "Field",
    "Variable",
    "Class",
    "Interface",
    "Module",
    "Property",
    "Unit",
    "Value",
    "Enum",
    "Keyword",
    "Snippet",
    "Color",
    "File",
    "Reference",
    "Folder",
    "EnumMember",
    "Constant",
    "Struct",
    "Event",
    "Operator",
    "TypeParameter",
];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

impl Editor {
    fn word_start(&self) -> Pos {
        let p = self.cur();
        let s = self.line();
        let mut col = p.col;
        while col > 0 && is_word(char_at(s, prev_col(s, col))) {
            col = prev_col(s, col);
        }
        pos(p.line, col)
    }

    /// Handles the keys of the menu and of snippets.
    pub fn complete_key(&mut self, k: Key) -> bool {
        use crate::key::Code;
        if k.is_ctrl(' ') {
            self.ask_completions(None);
            return true;
        }
        if k.is_ctrl('l') {
            self.snippet_jump(1);
            return true;
        }
        if k.is_ctrl('h') && self.snippet.is_some() {
            self.snippet_jump(-1);
            return true;
        }
        let down = k.is_ctrl('n') || (k == Key::new(Code::Down));
        let up = k.is_ctrl('p') || (k == Key::new(Code::Up));
        let Some(c) = self.completion.as_mut().filter(|c| !c.shown.is_empty()) else {
            if k.is_ctrl('n') || k.is_ctrl('p') {
                self.ask_completions(None);
                return true;
            }
            return self.snippet_type(k);
        };
        let n = c.shown.len();
        if down || up {
            c.at = (c.at + if down { 1 } else { n - 1 }) % n;
            c.scroll = 0;
            self.walk_item();
            self.ask_docs();
        } else if k.is_ctrl('f') {
            c.scroll += 4;
        } else if k.is_ctrl('b') {
            c.scroll = c.scroll.saturating_sub(4);
        } else if k.is_ctrl('e') {
            self.unwalk();
            self.completion = None;
            self.complete_token += 1;
        } else if k.is_ctrl('y') {
            self.accept();
        } else {
            return self.snippet_type(k);
        }
        true
    }

    /// Puts the word of the selected item into the text, so typing can go on after it.
    fn walk_item(&mut self) {
        self.unwalk();
        let (id, p) = (self.buf_id(), self.cur());
        let Some(c) = &self.completion else { return };
        let it = &c.items[c.shown[c.at]];
        let from = pos(p.line, it.from.min(p.col));
        let new = it.word().to_string();
        let old = self.line()[from.col..p.col].to_string();
        self.rewrite_input(vec![Input::Erase(old.chars().count()), Input::Text(new.clone())]);
        let e = self.edit(id, from, p, &new);
        self.set_cur(e);
        if let Some(c) = &mut self.completion {
            c.walked = Some((from, old));
        }
    }

    /// Brings back what was typed before `C-n`.
    fn unwalk(&mut self) {
        let Some((from, old)) = self.completion.as_mut().and_then(|c| c.walked.take()) else { return };
        let (id, p) = (self.buf_id(), self.cur());
        let n = self.line()[from.col..p.col].chars().count();
        // The empty text stands for the key, which the next rewrite takes out again.
        self.rewrite_input(vec![Input::Erase(n), Input::Text(old.clone()), Input::Text(String::new())]);
        let e = self.edit(id, from, p, &old);
        self.set_cur(e);
    }

    pub fn complete_typed(&mut self, c: char) {
        let id = self.buf_id();
        let trigger = self.clients_for(id, "completionProvider").into_iter().any(|i| {
            let list = &self.lsp.clients[&i].caps["completionProvider"]["triggerCharacters"];
            list.as_array().is_some_and(|l| l.iter().any(|t| t.as_str() == Some(c.encode_utf8(&mut [0; 4]))))
        });
        if trigger && !is_word(c) {
            // Between these marks people type text, not code.
            if c == ' ' || (self.buf().kind.name == "markdown" && c != '/') {
                self.completion = None;
                return;
            }
            return self.ask_completions(Some(c));
        }
        if c == '/' {
            return self.ask_completions(None);
        }
        if !is_word(c) && !(c == '-' && self.completion.is_some()) {
            self.completion = None;
            self.complete_token += 1;
            return;
        }
        if let Some(c) = &mut self.completion {
            c.walked = None;
        }
        match &self.completion {
            Some(x) if x.start.line == self.cur().line => {
                let again = x.partial.clone();
                self.sift();
                for i in again {
                    self.ask_one(i, json!({ "triggerKind": 3 }));
                }
            }
            _ if self.word_start().col + c.len_utf8() == self.cur().col || self.completion.is_none() => {
                self.ask_completions(None)
            }
            _ => {}
        }
    }

    pub fn complete_erased(&mut self) {
        let p = self.cur();
        let Some(c) = &mut self.completion else { return };
        c.walked = None;
        if p.line != c.start.line || p.col <= c.start.col {
            self.completion = None;
            self.complete_token += 1;
        } else {
            self.sift();
        }
    }

    fn ask_completions(&mut self, trigger: Option<char>) {
        let id = self.buf_id();
        self.complete_token += 1;
        let start = self.word_start();
        self.completion = Some(Completion {
            items: Vec::new(),
            shown: Vec::new(),
            at: 0,
            top: 0,
            start,
            partial: Vec::new(),
            scroll: 0,
            walked: None,
        });
        self.add_paths();
        let clients = self.clients_for(id, "completionProvider");
        if clients.is_empty() && trigger.is_none() {
            self.add_words();
        }
        let context = match trigger {
            Some(c) => json!({ "triggerKind": 2, "triggerCharacter": c.to_string() }),
            None => json!({ "triggerKind": 1 }),
        };
        for i in clients {
            let list = &self.lsp.clients[&i].caps["completionProvider"]["triggerCharacters"];
            let own = |c: char| list.as_array().is_some_and(|l| l.iter().any(|t| t.as_str() == Some(&c.to_string())));
            // A server gets only the trigger characters it knows.
            if trigger.is_none_or(own) {
                self.ask_one(i, context.clone());
            }
        }
        self.sift();
    }

    fn ask_one(&mut self, client: usize, context: Value) {
        let id = self.buf_id();
        let token = self.complete_token;
        let mut params = self.lsp_place(id, self.cur());
        params["context"] = context;
        self.ask_server(client, "textDocument/completion", params, move |ed, v| {
            if ed.complete_token != token || ed.mode != Mode::Insert || ed.buf_id() != id {
                return;
            }
            ed.add_items(client, &v);
        });
    }

    fn add_items(&mut self, client: usize, v: &Value) {
        let Some(c) = &self.completion else { return };
        let start = c.start;
        let list = v.as_array().or(v["items"].as_array());
        let defaults = &v["itemDefaults"];
        let t = &self.buf().text;
        let cur = self.cur();
        let mut new = Vec::new();
        for i in list.into_iter().flatten() {
            let label = i["label"].as_str().unwrap_or("").to_string();
            let edit = &i["textEdit"];
            let range = if edit.is_null() { &defaults["editRange"] } else { &edit["range"] };
            let range = if range["insert"].is_null() { range } else { &range["insert"] };
            let (from, to) = match range["start"].is_null() {
                false => {
                    let (a, b) = range_of(range, t);
                    // Typing went on since the question.
                    (a.col.min(cur.col), b.col.max(cur.col))
                }
                true => (start.col, cur.col),
            };
            let text =
                edit["newText"].as_str().or(i["textEditText"].as_str()).or(i["insertText"].as_str()).unwrap_or(&label);
            let format = i["insertTextFormat"].as_u64().or(defaults["insertTextFormat"].as_u64());
            let more = &i["labelDetails"];
            let detail =
                [&more["detail"], &more["description"]].iter().filter_map(|d| d.as_str()).collect::<Vec<_>>().join(" ");
            let docs = markdown(&i["documentation"]);
            let mut raw = i.clone();
            if raw["data"].is_null() && !defaults["data"].is_null() {
                raw["data"] = defaults["data"].clone();
            }
            new.push(Item {
                filter: i["filterText"].as_str().unwrap_or(&label).to_string(),
                sort: i["sortText"].as_str().unwrap_or(&label).to_string(),
                insert: text.to_string(),
                snippet: format == Some(2),
                kind: KINDS.get(i["kind"].as_u64().unwrap_or(0) as usize).copied().unwrap_or(""),
                detail,
                from,
                to,
                source: client,
                raw,
                docs: (!docs.is_empty()).then_some(docs),
                label,
            });
        }
        let empty = new.is_empty();
        if let Some(c) = &mut self.completion {
            c.items.retain(|i| i.source != client);
            c.items.extend(new);
            c.partial.retain(|p| *p != client);
            if v["isIncomplete"] == true {
                c.partial.push(client);
            }
        }
        if empty && self.completion.as_ref().is_some_and(|c| c.items.is_empty()) && start != self.cur() {
            self.add_words();
        }
        self.sift();
    }

    /// Words from the open files, when no server has something.
    fn add_words(&mut self) {
        let (cur, me) = (self.cur(), self.buf_id());
        let shown: Vec<BufId> = self.wins.values().map(|w| w.buf).collect();
        let Some(start) = self.completion.as_ref().map(|c| c.start) else { return };
        let mut seen = std::collections::HashSet::new();
        for b in self.bufs.values().filter(|b| b.is_file() && shown.contains(&b.id)) {
            for (l, s) in b.text.lines.iter().enumerate().take(20_000) {
                let mut at = 0;
                for w in s.split(|c: char| !is_word(c)) {
                    let here = b.id == me && l == cur.line && at == start.col;
                    if w.len() > 3 && w.len() < 60 && !here && !w.starts_with(|c: char| c.is_ascii_digit()) {
                        seen.insert(w);
                    }
                    at += w.len() + s[at + w.len()..].chars().next().map_or(0, |c| c.len_utf8());
                }
            }
        }
        let new: Vec<Item> = seen.into_iter().map(|w| plain(w, "Text", start.col, cur.col, WORDS)).collect();
        if let Some(c) = &mut self.completion {
            c.items.retain(|i| i.source != WORDS);
            c.items.extend(new);
        }
    }

    /// Files, when the text before the cursor looks like a path.
    fn add_paths(&mut self) {
        let p = self.cur();
        let s = &self.line()[..p.col];
        let from = s.rfind(|c: char| c.is_whitespace() || "\"'`()[]{}<>=,;|".contains(c)).map_or(0, |i| i + 1);
        let word = &s[from..];
        let Some(slash) = word.rfind('/') else { return };
        let dir = &word[..=slash];
        let rooted = dir.starts_with("./") || dir.starts_with("../") || dir.starts_with("~/") || dir.starts_with('/');
        if !rooted || dir.contains("://") || (dir == "/" && s[..from].trim_end().ends_with('<')) {
            return;
        }
        let base = self.buf().path.as_deref().and_then(|p| p.parent()).unwrap_or(&self.cwd);
        let full = if dir.starts_with('.') { base.join(dir) } else { crate::settings::home(dir) };
        let Ok(rd) = std::fs::read_dir(full) else { return };
        let start = from + slash + 1;
        let new: Vec<Item> = rd
            .flatten()
            .take(2000)
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let kind = if e.path().is_dir() { "Folder" } else { "File" };
                Some(plain(&name, kind, start, p.col, PATHS))
            })
            .collect();
        if let Some(c) = &mut self.completion {
            c.items.extend(new);
        }
    }

    /// Finds and sorts the items that fit the typed text.
    fn sift(&mut self) {
        let p = self.cur();
        let line = self.line().to_string();
        let Some(c) = &mut self.completion else { return };
        if p.line != c.start.line {
            self.completion = None;
            return;
        }
        let mut m = Matcher::new(Config::DEFAULT);
        let mut chars = Vec::new();
        let mut patterns: Vec<(usize, Atom)> = Vec::new();
        let mut hits: Vec<(u32, usize)> = Vec::new();
        for (i, it) in c.items.iter().enumerate() {
            let from = it.from.min(p.col);
            let k = match patterns.iter().position(|x| x.0 == from) {
                Some(k) => k,
                None => {
                    let typed = line.get(from..p.col).unwrap_or("");
                    let atom = Atom::new(typed, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy, false);
                    patterns.push((from, atom));
                    patterns.len() - 1
                }
            };
            chars.clear();
            if let Some(s) = patterns[k].1.score(Utf32Str::new(&it.filter, &mut chars), &mut m) {
                hits.push((s.into(), i));
            }
        }
        // Paths and server items come before plain words.
        hits.sort_by(|a, b| {
            let (x, y) = (&c.items[a.1], &c.items[b.1]);
            let far = |i: &Item| i.from < c.start.col;
            b.0.cmp(&a.0)
                .then_with(|| far(x).cmp(&far(y)))
                .then_with(|| x.sort.cmp(&y.sort))
                .then_with(|| x.label.len().cmp(&y.label.len()))
                .then_with(|| x.label.cmp(&y.label))
        });
        let old = c.shown.get(c.at).copied().filter(|_| c.at > 0);
        c.shown = hits.into_iter().take(300).map(|h| h.1).collect();
        c.at = old.and_then(|o| c.shown.iter().position(|s| *s == o)).unwrap_or(0);
        // The word is there in full already.
        if let [one] = c.shown[..]
            && c.items[one].source == WORDS
            && Some(c.items[one].insert.as_str()) == line.get(c.start.col..p.col)
        {
            c.shown.clear();
        }
        self.dirty = true;
        self.ask_docs();
    }

    /// Asks for the documentation of the selected item once.
    fn ask_docs(&mut self) {
        let token = self.complete_token;
        let lang = self.buf().kind.name;
        let Some(c) = &mut self.completion else { return };
        let Some(i) = c.shown.get(c.at).copied() else { return };
        let it = &mut c.items[i];
        let Some(client) = self.lsp.clients.get(&it.source) else { return };
        if it.docs.is_some() || client.caps["completionProvider"]["resolveProvider"] != true {
            return;
        }
        it.docs = Some(String::new());
        let (source, raw, label) = (it.source, it.raw.clone(), it.label.clone());
        self.ask_server(source, "completionItem/resolve", raw, move |ed, v| {
            let Some(c) = ed.completion.as_mut().filter(|_| ed.complete_token == token) else { return };
            let Some(it) = c.items.iter_mut().find(|i| i.source == source && i.label == label) else { return };
            let detail = v["detail"].as_str().map(|d| format!("```{lang}\n{d}\n```\n")).unwrap_or_default();
            it.docs = Some(format!("{detail}{}", markdown(&v["documentation"])));
            it.raw = v;
        });
    }

    fn accept(&mut self) {
        self.unwalk();
        self.complete_token += 1;
        let Some(mut c) = self.completion.take() else { return };
        let Some(i) = c.shown.get(c.at).copied() else { return };
        let it = c.items.swap_remove(i);
        let p = self.cur();
        let id = self.buf_id();
        let s = self.line();
        let from = it.from.min(p.col);
        let n = s[from..p.col].chars().count();
        let to = it.to.max(p.col).min(s.len());
        let indent = indent_of(s).to_string();
        let unit = self.indent_text(self.buf().width);
        let (text, stops) = if it.snippet { expand(&it.insert, &indent, &unit) } else { (it.insert.clone(), vec![]) };
        let text = if it.snippet { text } else { text.replace("\r\n", "\n") };
        self.rewrite_input(vec![Input::Erase(n), Input::Text(text.clone())]);
        let a = pos(p.line, from);
        let e = self.edit(id, a, pos(p.line, to), &text);
        self.set_cur(e);
        if !stops.is_empty() {
            let place = |i: usize| {
                let before = &text[..i];
                match before.rfind('\n') {
                    Some(j) => pos(a.line + before.matches('\n').count(), i - j - 1),
                    None => pos(a.line, a.col + i),
                }
            };
            let stops: Vec<Vec<(Pos, Pos)>> =
                stops.into_iter().map(|v| v.into_iter().map(|(x, y)| (place(x), place(y))).collect()).collect();
            let many = stops.len() > 1;
            self.snippet = Some(Snippet { buf: id, stops, at: 0, fresh: false });
            self.snippet_to(0);
            if !many {
                self.snippet = None;
            }
        }
        // Imports: some servers tell them only when asked.
        let edits = |v: &Value| v["additionalTextEdits"].as_array().cloned().unwrap_or_default();
        let own = edits(&it.raw);
        let resolves =
            self.lsp.clients.get(&it.source).is_some_and(|c| c.caps["completionProvider"]["resolveProvider"] == true);
        if !own.is_empty() {
            self.apply_text_edits(id, &own);
        } else if resolves && it.docs.as_deref().unwrap_or("").is_empty() {
            self.ask_server(it.source, "completionItem/resolve", it.raw, move |ed, v| {
                ed.apply_text_edits(id, &edits(&v))
            });
        }
    }

    // ---- snippets

    fn snippet_to(&mut self, i: usize) {
        let Some(s) = &mut self.snippet else { return };
        s.at = i;
        let (a, b) = s.stops[i][0];
        s.fresh = a != b;
        self.set_cur(b);
    }

    fn snippet_jump(&mut self, by: isize) {
        let Some(s) = &self.snippet else { return };
        let to = s.at as isize + by;
        self.completion = None;
        if to < 0 {
            return;
        }
        let last = to as usize + 1 >= s.stops.len();
        self.snippet_to((to as usize).min(s.stops.len() - 1));
        if last {
            self.snippet = None;
        }
    }

    /// The first typed character replaces the text that stands in a stop.
    fn snippet_type(&mut self, k: Key) -> bool {
        use crate::key::Code;
        let erase = matches!(k.code, Code::Backspace | Code::Delete);
        let Some(s) = self.snippet.as_mut().filter(|s| s.fresh) else { return false };
        if k.char().is_none() && !erase {
            return false;
        }
        s.fresh = false;
        let ((a, b), id) = (s.stops[s.at][0], s.buf);
        self.edit(id, a, b, "");
        self.set_cur(a);
        self.snippet_follow();
        erase
    }

    /// Copies the text of the stop to its other places. Forgets the snippet when the cursor leaves it.
    pub fn snippet_follow(&mut self) {
        let Some(s) = &self.snippet else { return };
        let id = s.buf;
        let all = || s.stops.iter().flatten();
        let (Some(first), Some(last)) = (all().map(|x| x.0.line).min(), all().map(|x| x.1.line).max()) else { return };
        let line = self.cur().line;
        if self.buf_id() != id || line < first || line > last {
            self.snippet = None;
            return;
        }
        let places = s.stops[s.at].clone();
        let at = s.at;
        let new = self.buf().text.slice(places[0].0, places[0].1);
        for i in 1..places.len() {
            let Some((a, b)) = self.snippet.as_ref().map(|s| s.stops[at][i]) else { return };
            if self.buf().text.slice(a, b) != new {
                let cur = self.cur();
                let e = self.edit(id, a, b, &new);
                self.set_cur(cur.shift(a, b, e));
                if let Some(s) = &mut self.snippet {
                    s.stops[at][i] = (a, e);
                }
            }
        }
    }
}

fn plain(w: &str, kind: &'static str, from: usize, to: usize, source: usize) -> Item {
    Item {
        label: w.into(),
        detail: String::new(),
        kind,
        filter: w.into(),
        sort: String::new(),
        insert: w.into(),
        snippet: false,
        from,
        to,
        source,
        raw: Value::Null,
        docs: None,
    }
}

/// The byte ranges of each stop, in the order they are visited.
type Stops = Vec<Vec<(usize, usize)>>;

/// Turns a snippet into plain text and its stops.
fn expand(src: &str, indent: &str, unit: &str) -> (String, Stops) {
    struct P<'a> {
        s: Vec<char>,
        i: usize,
        out: String,
        stops: Vec<(usize, usize, usize)>,
        texts: std::collections::HashMap<usize, String>,
        indent: &'a str,
        unit: &'a str,
    }
    impl P<'_> {
        fn number(&mut self) -> Option<usize> {
            let from = self.i;
            while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
            self.s[from..self.i].iter().collect::<String>().parse().ok()
        }
        fn push(&mut self, c: char) {
            match c {
                '\n' => {
                    self.out.push('\n');
                    self.out.push_str(self.indent);
                }
                '\t' => self.out.push_str(self.unit),
                '\r' => {}
                c => self.out.push(c),
            }
        }
        fn body(&mut self, inner: bool) {
            while let Some(c) = self.s.get(self.i).copied() {
                self.i += 1;
                match c {
                    '\\' => {
                        if let Some(n) = self.s.get(self.i).copied() {
                            self.i += 1;
                            self.push(n);
                        }
                    }
                    '}' if inner => return,
                    '$' => self.stop(),
                    c => self.push(c),
                }
            }
        }
        fn stop(&mut self) {
            let from = self.out.len();
            if let Some(n) = self.number() {
                if let Some(t) = self.texts.get(&n).cloned() {
                    self.out.push_str(&t);
                }
                return self.stops.push((n, from, self.out.len()));
            }
            if self.s.get(self.i) != Some(&'{') {
                // A variable like $TM_FILENAME has no text here.
                while self.s.get(self.i).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                    self.i += 1;
                }
                if self.i > 0 && self.s[self.i - 1] == '$' {
                    self.out.push('$');
                }
                return;
            }
            self.i += 1;
            let n = self.number();
            if n.is_none() {
                while self.s.get(self.i).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                    self.i += 1;
                }
            }
            let mark = self.s.get(self.i).copied();
            self.i += 1;
            match mark {
                Some(':') => self.body(true),
                Some('|') => {
                    // The first choice is as good as any.
                    let mut first = true;
                    while let Some(c) = self.s.get(self.i).copied() {
                        self.i += 1;
                        match c {
                            '|' => {
                                self.i += 1;
                                break;
                            }
                            ',' => first = false,
                            c if first => self.push(c),
                            _ => {}
                        }
                    }
                }
                Some('}') | None => {}
                Some(_) => {
                    while self.s.get(self.i).is_some_and(|c| *c != '}') {
                        self.i += 1;
                    }
                    self.i += 1;
                }
            }
            if let Some(n) = n {
                self.texts.entry(n).or_insert(self.out[from..].to_string());
                self.stops.push((n, from, self.out.len()));
            }
        }
    }
    let mut p = P {
        s: src.chars().collect(),
        i: 0,
        out: String::new(),
        stops: vec![],
        texts: Default::default(),
        indent,
        unit,
    };
    p.body(false);
    let mut order: Vec<usize> = p.stops.iter().map(|s| s.0).collect();
    order.sort_by_key(|n| if *n == 0 { usize::MAX } else { *n });
    order.dedup();
    let mut stops: Stops =
        order.iter().map(|n| p.stops.iter().filter(|s| s.0 == *n).map(|s| (s.1, s.2)).collect()).collect();
    if !stops.is_empty() && !order.contains(&0) {
        stops.push(vec![(p.out.len(), p.out.len())]);
    }
    (p.out, stops)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_expand_with_their_stops() {
        let (s, v) = expand("for (${1:i} of $2) {\n\t$0\n}$1", "  ", "    ");
        assert_eq!(s, "for (i of ) {\n      \n  }i");
        assert_eq!(v, [vec![(5, 6), (24, 25)], vec![(10, 10)], vec![(20, 20)]]);
        assert_eq!(expand("a\\$b ${1|x,y|}!", "", "").0, "a$b x!");
        assert_eq!(expand("foo($1)", "", "").1.len(), 2);
    }
}
