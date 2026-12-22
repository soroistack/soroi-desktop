use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Event, Key, Modifiers, Rect, Ui, UiBuilder, ViewportCommand, pos2};

use crate::features::apps::icons::Icons;
use crate::features::claude::{self, Chat};
use crate::features::clipboard::{self, page::ClipPage};
use crate::features::emoji::{self, page::EmojiPage};
use crate::features::{apps, calc, system, themes, web};
use crate::items::{Action, Item, Page, Run};
use crate::platform::{instance, spawn};
use crate::search::rank;
use crate::search::usage::{self, Usage};
use crate::settings::Settings;
use crate::theme::parts::Icon;
use crate::theme::{self, Choice, Palette, Theme};
use crate::ui::list::Section;
use crate::ui::search_bar::{self, Trailing};
use crate::ui::{actions, confirm, footer, list};

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub query: Option<String>,
    pub actions: bool,
    pub page: Option<String>,
    pub ask: Option<String>,
    pub clipboard: bool,
    pub emoji: bool,
    pub stay: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--screenshot" => o.screenshot = Some(PathBuf::from(value()?)),
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--query" => o.query = Some(value()?),
                "--page" => o.page = Some(value()?),
                "--ask" => o.ask = Some(value()?),
                "--actions" => o.actions = true,
                "--clipboard" => o.clipboard = true,
                "--emoji" => o.emoji = true,
                "--stay" => o.stay = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

enum View {
    Root,
    Chat(Chat),
    Theme { original: Choice, selected: usize },
    Clipboard(ClipPage),
    Emoji(EmojiPage),
}

struct Confirm {
    title: String,
    body: String,
    verb: String,
    run: Run,
}

struct Toast {
    ok: bool,
    title: String,
    detail: String,
    at: Instant,
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

pub struct App {
    settings: Settings,
    usage: Usage,
    icons: Icons,
    /// Apps and commands. The calculator and the fallbacks depend on the query, so they are made per query.
    items: Vec<Item>,
    query: String,
    sections: Vec<Section>,
    selected: usize,
    scroll_to: bool,
    dirty: bool,
    view: View,
    /// Text of the chat and theme pages. The root query stays as it was.
    input: String,
    actions: Option<usize>,
    confirm: Option<Confirm>,
    bug: soroi_desktop_report::BugDialog,
    toast: Option<Toast>,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    instance: Option<Receiver<String>>,
    had_focus: bool,
    stay: bool,
    tab: bool,
    close: bool,
    footer_rect: Rect,
    shot: Option<Shot>,
}

/// Work that needs no window: the app list, launch counts and the desktop theme.
pub struct Preload {
    items: Vec<Item>,
    usage: Usage,
    system_palette: Option<Palette>,
}

pub fn preload() -> Preload {
    let mut items = apps::items(&apps::desktop::scan());
    items.extend(system::items());
    items.push(clipboard::item());
    items.push(emoji::item());
    Preload { items, usage: Usage::load(), system_palette: theme::detect_system() }
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        opts: Options,
        listener: Option<std::os::unix::net::UnixListener>,
        preload: std::thread::JoinHandle<Preload>,
    ) -> App {
        let ctx = &cc.egui_ctx;
        theme::install(ctx);
        let shot = opts.screenshot.is_some();
        let mut settings = if shot { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let icons = Icons::new(ctx);
        let Preload { items, usage, system_palette } = preload.join().unwrap_or_else(|_| self::preload());
        let mut app = App {
            settings,
            usage,
            icons,
            items,
            query: opts.query.clone().unwrap_or_default(),
            sections: Vec::new(),
            selected: 0,
            scroll_to: false,
            dirty: true,
            view: View::Root,
            input: String::new(),
            actions: opts.actions.then_some(0),
            confirm: None,
            bug: Default::default(),
            toast: None,
            system_palette,
            applied: None,
            instance: listener.map(|l| instance::listen(l, ctx.clone())),
            had_focus: false,
            stay: opts.stay || shot,
            tab: false,
            close: false,
            footer_rect: Rect::NOTHING,
            shot: opts.screenshot.map(|path| Shot {
                path,
                frames: 0,
                requested: false,
                image: Arc::new(Mutex::new(None)),
                started: Instant::now(),
            }),
        };
        match opts.page.as_deref() {
            Some("chat") => app.view = View::Chat(if shot { Chat::demo() } else { Chat::default() }),
            Some("theme") => app.open_page(Page::Theme),
            Some("clipboard") => app.view = View::Clipboard(ClipPage::demo()),
            Some("emoji") => app.view = View::Emoji(EmojiPage::demo()),
            Some("confirm") => {
                app.confirm = system::items().into_iter().find(|i| i.id == "system:shutdown").and_then(|i| {
                    match &i.actions[0].run {
                        Run::Confirm { title, body, verb, run } => Some(Confirm {
                            title: title.clone(),
                            body: body.clone(),
                            verb: verb.clone(),
                            run: (**run).clone(),
                        }),
                        _ => None,
                    }
                })
            }
            _ => {}
        }
        if let Some(q) = opts.ask {
            let mut chat = Chat::default();
            if !q.trim().is_empty() {
                chat.ask(ctx, &app.settings.claude, q.trim());
            }
            app.view = View::Chat(chat);
        }
        if opts.clipboard {
            app.open_page(Page::Clipboard);
        }
        if opts.emoji {
            app.open_page(Page::Emoji);
        }
        if !app.query.is_empty() {
            search_bar::cursor_to_end(ctx, &app.query);
        }
        app
    }

    fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| fallback(ctx))
    }

    fn theme_options(&self, ctx: &egui::Context) -> Vec<themes::ThemeOption> {
        themes::options(&self.input, self.system_palette(ctx), self.system_palette.is_some())
    }

    /// The palette to draw with. The theme page previews its selected row.
    fn palette(&self, ctx: &egui::Context) -> Palette {
        let choice = match &self.view {
            View::Theme { selected, .. } => {
                self.theme_options(ctx).get(*selected).map(|o| o.choice).unwrap_or(self.settings.theme)
            }
            _ => self.settings.theme,
        };
        match choice {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette(ctx),
        }
    }

    fn rebuild(&mut self) {
        // ":" opens the emoji picker, and ":heart" searches it.
        if let Some(rest) = self.query.strip_prefix(':').map(String::from) {
            self.query.clear();
            self.open_page(Page::Emoji);
            self.input = rest;
        }
        let q = self.query.trim().to_string();
        let now = usage::now();
        let mut sections = Vec::new();
        if q.is_empty() {
            let suggestions: Vec<Item> = self
                .usage
                .top(12, now)
                .iter()
                .filter_map(|id| self.items.iter().find(|i| &i.id == id))
                .take(5)
                .cloned()
                .collect();
            let shown: HashSet<String> = suggestions.iter().map(|i| i.id.clone()).collect();
            let rest = |kind: &str| -> Vec<Item> {
                self.items.iter().filter(|i| i.kind == kind && !shown.contains(&i.id)).cloned().collect()
            };
            let (commands, apps) = (rest("Command"), rest("Application"));
            sections.push(Section { title: "Suggestions".into(), items: suggestions });
            sections.push(Section { title: "Commands".into(), items: commands });
            sections.push(Section { title: "Applications".into(), items: apps });
        } else {
            if let Some(c) = calc::item(&q) {
                sections.push(Section { title: "Calculator".into(), items: vec![c] });
            }
            let mut scored: Vec<(f32, &Item)> = self
                .items
                .iter()
                .filter_map(|i| rank::score(&q, i).map(|s| (s + self.usage.boost(&i.id, now), i)))
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
            sections.push(Section {
                title: "Results".into(),
                items: scored.into_iter().take(30).map(|(_, i)| i.clone()).collect(),
            });
            let mut fallbacks = vec![claude::fallback(&q)];
            fallbacks.extend(web::items(&q));
            sections.push(Section { title: format!("Use \u{201c}{q}\u{201d} with"), items: fallbacks });
        }
        self.sections = sections;
        self.selected = 0;
        self.scroll_to = true;
        self.dirty = false;
    }

    fn count(&self) -> usize {
        self.sections.iter().map(|s| s.items.len()).sum()
    }

    fn selected_item(&self) -> Option<&Item> {
        self.sections.iter().flat_map(|s| &s.items).nth(self.selected)
    }

    /// What Ctrl+K lists on the current page.
    fn current_actions(&self) -> (String, Vec<Action>) {
        match &self.view {
            View::Root => self.selected_item().map(|i| (i.title.clone(), i.actions.clone())).unwrap_or_default(),
            View::Chat(chat) => {
                let mut v = Vec::new();
                if let Some(a) = chat.last_answer() {
                    v.push(Action::new("Copy Answer", Icon::Copy, Run::Copy(a.to_string())).hint("Ctrl Shift C"));
                }
                if let Some(r) = chat.resume_in_terminal(&self.settings.claude) {
                    v.push(Action::new("Continue in Terminal", Icon::Terminal, r).hint("Ctrl T"));
                }
                v.push(Action::new("New Chat", Icon::Sparkle, Run::AskClaude(String::new())));
                ("Ask Claude".into(), v)
            }
            View::Theme { .. } => (String::new(), Vec::new()),
            View::Clipboard(page) => {
                page.current().map(|e| (clipboard::page::title(&e.text), clipboard::actions(e))).unwrap_or_default()
            }
            View::Emoji(page) => page
                .current()
                .map(|e| (e.name.to_string(), emoji::actions(e, self.settings.emoji_tone)))
                .unwrap_or_default(),
        }
    }

    fn run(&mut self, ctx: &egui::Context, run: Run, from: Option<String>) {
        if self.shot.is_some() {
            return;
        }
        if let Some(id) = from.filter(|id| id != calc::ID && !id.starts_with("web:")) {
            self.usage.record(&id);
            self.dirty = true;
        }
        match run {
            Run::Launch(l) => self.finish(apps::launch(&l)),
            Run::Copy(text) => {
                crate::platform::clipboard::copy(ctx, &text);
                if matches!(self.view, View::Root | View::Clipboard(_)) {
                    self.close = true;
                } else {
                    self.notify(true, "Copied", &text);
                }
            }
            Run::Open(target) => {
                let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
                self.finish(spawn::detached(&[opener.into(), target], None, &[]))
            }
            Run::Command(argv) => self.finish(spawn::detached(&argv, None, &[])),
            Run::Confirm { title, body, verb, run } => self.confirm = Some(Confirm { title, body, verb, run: *run }),
            Run::AskClaude(q) => {
                let mut chat = Chat::default();
                if !q.is_empty() {
                    chat.ask(ctx, &self.settings.claude, &q);
                }
                self.view = View::Chat(chat);
                self.input.clear();
            }
            Run::Page(p) => self.open_page(p),
            Run::ReportBug => self.bug.open(),
            Run::CrashReports => {
                self.settings.crash_reports = !self.settings.crash_reports;
                soroi_desktop_report::set_enabled(self.settings.crash_reports);
                if self.shot.is_none() {
                    self.settings.save();
                }
                if self.settings.crash_reports {
                    self.notify(true, "Crash reports on", "After a crash, the next start sends it");
                } else {
                    self.notify(true, "Crash reports off", "Nothing is sent by itself");
                }
            }
            Run::DeleteClip(text) => {
                if let View::Clipboard(page) = &mut self.view {
                    page.replace(clipboard::delete(&text));
                }
            }
            Run::Emoji { base, text, paste } => {
                emoji::remember(base);
                crate::platform::clipboard::copy(ctx, &text);
                if paste {
                    crate::platform::paste::after_close();
                }
                self.close = true;
            }
            Run::SkinTone(tone) => {
                self.settings.emoji_tone = tone;
                self.settings.save();
            }
            Run::ClearClipboard => {
                if let View::Clipboard(page) = &mut self.view {
                    page.replace(clipboard::clear());
                }
            }
        }
    }

    fn open_page(&mut self, page: Page) {
        match page {
            Page::Theme => {
                self.input.clear();
                let current = self.settings.theme;
                let opts = themes::options("", Palette::RosePine, false);
                let selected = opts.iter().position(|o| o.choice == current).unwrap_or(0);
                self.view = View::Theme { original: current, selected };
            }
            Page::Clipboard => {
                self.input.clear();
                self.view = View::Clipboard(ClipPage::load());
            }
            Page::Emoji => {
                self.input.clear();
                self.view = View::Emoji(EmojiPage::load());
            }
        }
    }

    fn finish(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => self.close = true,
            Err(e) => self.notify(false, "Cannot start", &e),
        }
    }

    fn notify(&mut self, ok: bool, title: &str, detail: &str) {
        let detail = detail.lines().next().unwrap_or("").chars().take(60).collect();
        self.toast = Some(Toast { ok, title: title.into(), detail, at: Instant::now() });
    }

    fn back(&mut self) {
        self.view = View::Root;
        self.input.clear();
        self.actions = None;
    }

    fn move_selection(&mut self, step: isize, count: usize) -> usize {
        let cur = match &self.view {
            View::Theme { selected, .. } => *selected,
            View::Clipboard(page) => page.selected,
            _ => self.selected,
        };
        if count == 0 {
            return 0;
        }
        let next = (cur as isize).saturating_add(step).clamp(0, count as isize - 1) as usize;
        match &mut self.view {
            View::Theme { selected, .. } => *selected = next,
            View::Clipboard(page) => {
                page.selected = next;
                page.scroll_to = true;
            }
            _ => {
                self.selected = next;
                self.scroll_to = true;
            }
        }
        next
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let press = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let tab = std::mem::take(&mut self.tab);
        if self.confirm.is_some() || self.bug.is_open() {
            return;
        }
        let (_, acts) = self.current_actions();
        if let Some(sel) = self.actions {
            if press(Modifiers::NONE, Key::Escape) || press(Modifiers::COMMAND, Key::K) {
                self.actions = None;
            } else if press(Modifiers::NONE, Key::ArrowDown) || press(Modifiers::CTRL, Key::N) {
                self.actions = Some((sel + 1).min(acts.len().saturating_sub(1)));
            } else if press(Modifiers::NONE, Key::ArrowUp) || press(Modifiers::CTRL, Key::P) {
                self.actions = Some(sel.saturating_sub(1));
            } else if press(Modifiers::NONE, Key::Enter) {
                self.actions = None;
                if let Some(a) = acts.get(sel) {
                    let from = self.selected_item().map(|i| i.id.clone()).filter(|_| matches!(self.view, View::Root));
                    self.run(ctx, a.run.clone(), from);
                }
            }
            return;
        }
        if !acts.is_empty() && press(Modifiers::COMMAND, Key::K) {
            self.actions = Some(0);
            return;
        }
        let count = match &self.view {
            View::Root => self.count(),
            View::Theme { .. } => self.theme_options(ctx).len(),
            View::Clipboard(page) => page.len(),
            View::Chat(_) | View::Emoji(_) => 0,
        };
        if !matches!(self.view, View::Chat(_) | View::Emoji(_)) {
            let page = 8;
            for (m, k, step) in [
                (Modifiers::NONE, Key::ArrowDown, 1),
                (Modifiers::NONE, Key::ArrowUp, -1),
                (Modifiers::CTRL, Key::N, 1),
                (Modifiers::CTRL, Key::P, -1),
                (Modifiers::NONE, Key::PageDown, page),
                (Modifiers::NONE, Key::PageUp, -page),
            ] {
                if press(m, k) {
                    self.move_selection(step, count);
                }
            }
        }
        match &mut self.view {
            View::Root => {
                if press(Modifiers::NONE, Key::Escape) {
                    if self.query.is_empty() {
                        self.close = true;
                    } else {
                        self.query.clear();
                        self.dirty = true;
                    }
                }
                if tab {
                    let q = self.query.trim().to_string();
                    self.run(ctx, Run::AskClaude(q), Some("claude:ask".into()));
                } else if press(Modifiers::NONE, Key::Enter)
                    && let Some(item) = self.selected_item().cloned()
                    && let Some(a) = item.actions.first()
                {
                    self.run(ctx, a.run.clone(), Some(item.id.clone()));
                }
            }
            View::Chat(chat) => {
                if press(Modifiers::NONE, Key::Escape) {
                    if chat.busy() {
                        chat.stop();
                    } else {
                        self.back();
                        return;
                    }
                }
                if press(Modifiers::NONE, Key::Enter) {
                    let q = self.input.trim().to_string();
                    if !q.is_empty() {
                        chat.ask(ctx, &self.settings.claude, &q);
                        self.input.clear();
                    }
                }
                let copy = Modifiers { ctrl: true, shift: true, ..Modifiers::NONE };
                if press(copy, Key::C) {
                    if let Some(a) = chat.last_answer().map(str::to_string) {
                        self.run(ctx, Run::Copy(a), None);
                    }
                } else if press(Modifiers::CTRL, Key::T)
                    && let Some(r) = chat.resume_in_terminal(&self.settings.claude)
                {
                    self.run(ctx, r, None);
                }
            }
            View::Theme { original, selected } => {
                let (original, selected) = (*original, *selected);
                if press(Modifiers::NONE, Key::Escape) {
                    self.settings.theme = original;
                    self.back();
                } else if press(Modifiers::NONE, Key::Enter) {
                    self.pick_theme(ctx, selected);
                }
            }
            View::Clipboard(page) => {
                let all = Modifiers { ctrl: true, shift: true, ..Modifiers::NONE };
                if press(Modifiers::NONE, Key::Escape) {
                    if self.input.is_empty() {
                        self.back();
                    } else {
                        self.input.clear();
                        page.set_filter("");
                    }
                } else if let Some(e) = page.current().cloned() {
                    let acts = clipboard::actions(&e);
                    let run = if press(Modifiers::NONE, Key::Enter) {
                        Some(&acts[0])
                    } else if press(all, Key::D) {
                        Some(&acts[2])
                    } else if press(Modifiers::CTRL, Key::D) {
                        Some(&acts[1])
                    } else {
                        None
                    };
                    if let Some(a) = run {
                        self.run(ctx, a.run.clone(), None);
                    }
                }
            }
            View::Emoji(page) => {
                for (m, k, step) in [
                    (Modifiers::NONE, Key::ArrowDown, 1),
                    (Modifiers::NONE, Key::ArrowUp, -1),
                    (Modifiers::CTRL, Key::N, 1),
                    (Modifiers::CTRL, Key::P, -1),
                    (Modifiers::NONE, Key::PageDown, 6),
                    (Modifiers::NONE, Key::PageUp, -6),
                ] {
                    if press(m, k) {
                        page.move_rows(step);
                    }
                }
                for (k, step) in [(Key::ArrowRight, 1), (Key::ArrowLeft, -1)] {
                    if press(Modifiers::NONE, k) {
                        page.move_by(step);
                    }
                }
                if press(Modifiers::NONE, Key::Escape) {
                    if self.input.is_empty() {
                        self.back();
                    } else {
                        self.input.clear();
                    }
                } else if let Some(e) = page.current() {
                    let mut acts = emoji::actions(e, self.settings.emoji_tone).into_iter();
                    let keys =
                        [(Modifiers::NONE, Key::Enter), (Modifiers::CTRL, Key::Enter), (Modifiers::CTRL, Key::T)];
                    if let Some(a) = keys.iter().position(|&(m, k)| press(m, k)).and_then(|i| acts.nth(i)) {
                        self.run(ctx, a.run, None);
                    }
                }
            }
        }
    }

    fn pick_theme(&mut self, ctx: &egui::Context, i: usize) {
        if let Some(o) = self.theme_options(ctx).get(i) {
            self.settings.theme = o.choice;
            if self.shot.is_none() {
                self.settings.save();
            }
        }
        self.back();
    }

    fn take_messages(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.instance {
            while let Ok(msg) = rx.try_recv() {
                if msg == "toggle" {
                    self.close = true;
                }
            }
        }
        // Closes when another window takes the focus, like a menu.
        match ctx.input(|i| i.viewport().focused) {
            Some(true) => self.had_focus = true,
            Some(false) if self.had_focus && !self.stay && self.confirm.is_none() && !self.bug.is_open() => {
                self.close = true
            }
            _ => {}
        }
        if let View::Chat(chat) = &mut self.view {
            chat.poll();
        }
        self.icons.poll(ctx);
    }

    fn page(&mut self, ui: &mut Ui, t: &Theme) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, t.base);
        let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + search_bar::H));
        let foot = Rect::from_min_max(pos2(full.min.x, full.max.y - footer::H), full.max);
        let body = Rect::from_min_max(pos2(full.min.x, bar.max.y), pos2(full.max.x, foot.min.y));
        self.footer_rect = foot;
        let focus = self.actions.is_none() && self.confirm.is_none() && !self.bug.is_open();

        let model = self.settings.claude.model.clone();
        let changed = ui
            .scope_builder(UiBuilder::new().max_rect(bar), |ui| match &self.view {
                View::Root => {
                    let trailing = (!self.query.trim().is_empty()).then_some(Trailing::Hint("Ask Claude", "Tab"));
                    let b =
                        search_bar::show(ui, t, &mut self.query, "Search apps and commands", false, trailing, focus);
                    (b.changed, false)
                }
                View::Chat(chat) => {
                    let hint = if chat.exchanges.is_empty() { "Ask Claude anything" } else { "Ask a follow-up" };
                    let trailing = if chat.busy() { Trailing::Hint("Stop", "Esc") } else { Trailing::Tag(&model) };
                    let b = search_bar::show(ui, t, &mut self.input, hint, true, Some(trailing), focus);
                    (false, b.back)
                }
                View::Theme { .. } => {
                    let b = search_bar::show(ui, t, &mut self.input, "Filter themes", true, None, focus);
                    if b.changed
                        && let View::Theme { selected, .. } = &mut self.view
                    {
                        *selected = 0;
                    }
                    (false, b.back)
                }
                View::Clipboard(_) => {
                    let b = search_bar::show(ui, t, &mut self.input, "Search clipboard history", true, None, focus);
                    (false, b.back)
                }
                View::Emoji(_) => {
                    let b = search_bar::show(ui, t, &mut self.input, "Search emojis", true, None, focus);
                    (false, b.back)
                }
            })
            .inner;
        if let View::Clipboard(page) = &mut self.view {
            page.set_filter(&self.input);
        }
        if changed.0 {
            self.dirty = true;
        }
        if changed.1 {
            if let View::Theme { original, .. } = self.view {
                self.settings.theme = original;
            }
            self.back();
        }
        if self.dirty {
            self.rebuild();
        }
        if let View::Emoji(page) = &mut self.view {
            page.set_filter(&self.input);
        }

        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| match &mut self.view {
            View::Root => {
                let picked = list::show(
                    ui,
                    t,
                    &self.sections,
                    self.selected,
                    std::mem::take(&mut self.scroll_to),
                    &mut self.icons,
                );
                if let Some(i) = picked.hovered {
                    self.selected = i;
                }
                if let Some(i) = picked.clicked {
                    self.selected = i;
                    if let Some(item) = self.selected_item().cloned()
                        && let Some(a) = item.actions.first()
                    {
                        self.run(&ctx, a.run.clone(), Some(item.id.clone()));
                    }
                }
            }
            View::Chat(chat) => claude::chat::show(ui, t, chat),
            View::Clipboard(page) => {
                let (clicked, hovered) = clipboard::page::show(ui, t, page);
                if let Some(i) = hovered.or(clicked) {
                    page.selected = i;
                }
                if clicked.is_some()
                    && let Some(e) = page.current()
                {
                    let text = e.text.clone();
                    self.run(&ctx, Run::Copy(text), None);
                }
            }
            View::Emoji(page) => {
                let picked = emoji::page::show(ui, t, page, self.settings.emoji_tone);
                if let Some(i) = picked.hovered.or(picked.clicked) {
                    page.selected = i;
                }
                let run = match picked.tone {
                    Some(tone) => Some(Run::SkinTone(tone)),
                    None => picked.clicked.and(page.current()).map(|e| {
                        let copy = ui.input(|i| i.modifiers.ctrl);
                        emoji::actions(e, self.settings.emoji_tone).swap_remove(copy as usize).run
                    }),
                };
                if let Some(run) = run {
                    self.run(&ctx, run, None);
                }
            }
            View::Theme { selected, .. } => {
                let selected = *selected;
                let opts = self.theme_options(&ctx);
                let mut pick = None;
                egui::ScrollArea::vertical().id_salt("themes").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(8.0);
                    for (i, o) in opts.iter().enumerate() {
                        if themes::row(ui, t, o, i == selected, o.choice == self.settings.theme).clicked() {
                            pick = Some(i);
                        }
                    }
                });
                if let Some(i) = pick {
                    self.pick_theme(&ctx, i);
                }
            }
        });

        let (title, primary) = match &self.view {
            View::Root => ("Beacon", self.selected_item().and_then(|i| i.actions.first()).map(|a| a.title.clone())),
            View::Chat(_) => ("Ask Claude", Some("Send".to_string())),
            View::Theme { .. } => ("Themes", Some("Use Theme".to_string())),
            View::Clipboard(page) => ("Clipboard History", page.current().map(|_| "Copy".to_string())),
            View::Emoji(page) => ("Emoji Picker", page.current().map(|_| "Paste".to_string())),
        };
        let has_actions = !self.current_actions().1.is_empty();
        let toast = self.toast.as_ref().map(|x| footer::Toast { ok: x.ok, title: &x.title, detail: &x.detail });
        let clicks = ui
            .scope_builder(UiBuilder::new().max_rect(foot), |ui| {
                footer::show(
                    ui,
                    t,
                    footer::Footer {
                        title,
                        toast,
                        primary: primary.as_deref().map(|p| (p, "Enter")),
                        actions: has_actions,
                    },
                )
            })
            .inner;
        if clicks.actions {
            self.actions = if self.actions.is_some() { None } else { Some(0) };
        }
        if clicks.primary {
            ctx.input_mut(|i| {
                i.events.push(Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
            });
            ctx.request_repaint();
        }
    }

    fn overlays(&mut self, ctx: &egui::Context, t: &Theme) {
        if let Some(sel) = self.actions {
            let (title, acts) = self.current_actions();
            let (clicked, menu) = actions::show(ctx, t, &title, &acts, sel, self.footer_rect);
            if let Some(i) = clicked {
                self.actions = None;
                let from = self.selected_item().map(|it| it.id.clone()).filter(|_| matches!(self.view, View::Root));
                self.run(ctx, acts[i].run.clone(), from);
            } else if ctx.input(|i| {
                i.pointer.any_click()
                    && i.pointer.interact_pos().is_some_and(|p| !menu.contains(p) && !self.footer_rect.contains(p))
            }) {
                self.actions = None;
            }
        }
        if let Some(c) = &self.confirm {
            match confirm::show(ctx, t, &c.title, &c.body, &c.verb) {
                Some(true) => {
                    let run = self.confirm.take().map(|c| c.run);
                    if let Some(r) = run {
                        self.run(ctx, r, None);
                    }
                }
                Some(false) => self.confirm = None,
                None => {}
            }
        }
        self.bug.show(ctx, t);
        if let Some(toast) = &self.toast {
            let life = if toast.ok { 2.5 } else { 5.0 };
            if toast.at.elapsed().as_secs_f32() > life {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        // Waits a moment so icons can load, and for a Claude answer to finish.
        let answering = matches!(&self.view, View::Chat(c) if c.busy());
        if !shot.requested && !answering && shot.frames >= 10 && shot.started.elapsed() > Duration::from_millis(1200) {
            let slot = shot.image.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(img);
                }
            });
            shot.requested = true;
        }
        let image = shot.image.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = image {
            match save_png(&shot.path, &img) {
                Ok(()) => eprintln!("saved {}", shot.path.display()),
                Err(e) => eprintln!("screenshot failed: {e}"),
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if shot.started.elapsed() > Duration::from_secs(20) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    /// Tab asks Claude. It arrives here before egui can use it to move the keyboard focus.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        raw_input.events.retain(|e| match e {
            Event::Key { key: Key::Tab, pressed, modifiers, .. } if modifiers.is_none() => {
                if *pressed {
                    self.tab = true;
                }
                false
            }
            _ => true,
        });
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        self.take_messages(&ctx);
        self.keys(&ctx);
        if self.dirty {
            self.rebuild();
        }
        self.page(ui, &t);
        self.overlays(&ctx, &t);
        self.screenshot(&ctx);
        if self.close {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

/// The palette when the desktop names no known theme: Rosé Pine in dark mode, Dawn in light mode.
fn fallback(ctx: &egui::Context) -> Palette {
    match ctx.system_theme() {
        Some(egui::Theme::Light) => Palette::RosePineDawn,
        _ => Palette::RosePine,
    }
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}
