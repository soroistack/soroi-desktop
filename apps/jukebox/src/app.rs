use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Id, Key as K, Margin, Modifiers, Order, Sense, Ui, vec2};

use crate::api::Api;
use crate::art::Covers;
use crate::drops::{Drops, Gone};
use crate::fresh::Fresh;
use crate::mixes::{self, Mixes, Seen};
use crate::model::{Cmd, Collection, Device, Event, LIKED, Now, Queue, Shelf, Source, Start, Track, kind, link};
use crate::settings::Settings;
use crate::sound::{Sound, State, Tune};
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::{art, auth, demo, drops, fresh, kept, near, player, sound, views};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Now,
    Search,
    /// The liked songs, a playlist or an album, by its key.
    List(String),
    /// An artist, by the URI.
    Artist(String),
    Mixes,
    Settings,
    /// The guide to the sign-in.
    Connect,
}

#[derive(Default)]
pub struct Options {
    pub theme: Option<Choice>,
    pub demo: bool,
    pub page: Option<Page>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--demo" => o.demo = true,
                "--page" => {
                    o.page = Some(match value()?.as_str() {
                        "home" => Page::Home,
                        "now" => Page::Now,
                        "search" => Page::Search,
                        "liked" => Page::List(LIKED.into()),
                        "mixes" => Page::Mixes,
                        "settings" => Page::Settings,
                        "connect" => Page::Connect,
                        _ => return Err("--page is home, now, search, liked, mixes, settings or connect".into()),
                    })
                }
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

struct Toast {
    ok: bool,
    title: String,
    detail: String,
    at: Instant,
}

/// The songs of a list that have loaded so far.
#[derive(Default)]
pub struct Songs {
    pub tracks: Vec<Track>,
    pub total: usize,
    pub loading: bool,
    pub error: Option<String>,
}

/// The home page. A part is None until it loads.
#[derive(Default)]
pub struct Home {
    asked: bool,
    recent: Option<Vec<(String, Collection)>>,
    pub songs: Option<Vec<Track>>,
    pub artists: Option<Vec<Collection>>,
    pub latest: Option<Vec<Collection>>,
    pub new: Option<Vec<Collection>>,
    pub spotify: Option<Vec<Collection>>,
    pub error: Option<String>,
    /// What the last frame showed, row by row, each with the middle of its x range.
    pub grid: Vec<Vec<(f32, Spot)>>,
}

/// A thing on the home page to open or play.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    /// A song, and the ones that play after it.
    Song(Track, Vec<String>),
    Tile(Collection),
}

/// The records of an artist. None until they load.
#[derive(Default)]
pub struct Artist {
    pub who: Collection,
    pub albums: Option<Vec<Collection>>,
    pub singles: Option<Vec<Collection>>,
    pub error: Option<String>,
}

/// A running radio: a song, and what Spotify picks to go with it.
pub struct Radio {
    pub seed: Track,
    /// The mix that gets the songs the person likes.
    mix: Option<usize>,
    pub since: Instant,
    /// Jukebox has the artists of this radio.
    learned: bool,
}

/// The number of the spot to the right (`dx`), or the closest one in a row below (`dy`).
fn step(grid: &[Vec<(f32, Spot)>], pick: usize, dx: isize, dy: isize) -> usize {
    let mut first = 0;
    let starts = grid.iter().map(|r| (first, first += r.len()).0).collect::<Vec<usize>>();
    let Some(row) = starts.iter().rposition(|&s| s <= pick) else { return 0 };
    let to = row.saturating_add_signed(dy).min(grid.len() - 1);
    if to == row {
        return pick.saturating_add_signed(dx).min(first - 1);
    }
    let x = grid[row][pick - starts[row]].0;
    let far = |i: &usize| (grid[to][*i].0 - x).abs();
    starts[to] + (0..grid[to].len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
}

#[derive(Default)]
pub struct Search {
    pub query: String,
    /// The query the results belong to.
    pub ran: String,
    pub tracks: Vec<Track>,
    /// The albums, the artists, the playlists and the podcasts.
    pub lists: [Vec<Collection>; 4],
    /// 0 for the songs, then the lists.
    pub tab: usize,
    pub waiting: bool,
    pub error: Option<String>,
    /// When the typed query runs. Each key press moves it.
    due: Option<Instant>,
    id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Devices,
    Playlists,
}

/// The floating list of devices or playlists.
pub struct Picker {
    pub kind: PickKind,
    pub filter: String,
    pub at: usize,
}

pub struct App {
    pub demo: bool,
    pub settings: Settings,
    pub client_id: String,
    pub page: Page,
    /// The pages an album or an artist was opened from, the last one at the end.
    pub back: Vec<Page>,
    cmd: Sender<Cmd>,
    events: Receiver<Event>,
    pub connected: bool,
    pub name: String,
    pub signing: Option<auth::Pending>,
    /// The guide is past the step that makes the client ID.
    pub has_key: bool,
    pub opened_dashboard: bool,
    pub sound: Sound,
    /// The key for the player, only until it is saved.
    pub sound_key: String,
    signed: (Sender<auth::Outcome>, Receiver<auth::Outcome>),
    pub now: Now,
    pub queue: Queue,
    /// The queue shows what played before.
    pub show_played: bool,
    pub radio: Option<Radio>,
    pub devices: Vec<Device>,
    pub playlists: Vec<Collection>,
    /// The playlists the person keeps in the sidebar that Spotify does not list as theirs.
    pub kept: Vec<Collection>,
    /// What the person opened so far, by URI.
    pub opened: HashMap<String, Collection>,
    pub artists: HashMap<String, Artist>,
    pub lists: HashMap<String, Songs>,
    pub home: Home,
    pub mixes: Mixes,
    /// New songs, picked on this computer.
    pub fresh: Fresh,
    pub drops: Drops,
    /// The playlist that may lose songs once the new sign-in is through.
    wants: Option<String>,
    /// How far the look for new songs is, while it runs.
    pub looking: Option<String>,
    pub look_error: Option<String>,
    /// How far the sort of the liked songs is, while it runs.
    pub sorting: Option<String>,
    pub sort_error: Option<String>,
    /// The new name of the open mix, while the person types it.
    pub renaming: Option<String>,
    /// The song that already got its score change, until the next one plays.
    left: String,
    /// Songs known to be in the liked songs.
    pub saved: HashSet<String>,
    pub search: Search,
    pub focus_query: bool,
    /// The selected row of the page.
    pub pick: Option<usize>,
    /// Scrolls to the selected row once, after a key moved it.
    pub reveal: bool,
    /// The scroll offset and the height of the list, from the last frame.
    pub scroll: (f32, f32),
    pub picker: Option<Picker>,
    /// What to play once the person picks a device.
    waiting: Option<Start>,
    /// The volume to go back to after a mute.
    unmute: u8,
    pub covers: Covers,
    /// Spotify's full logo, and its icon for the narrow rail.
    pub logo: [egui::TextureHandle; 2],
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub bug: soroi_desktop_report::BugDialog,
    toast: Option<Toast>,
    pub show_keys: bool,
}

pub const QUERY_ID: &str = "jukebox-query";
pub const CLIENT_ID: &str = "jukebox-client";
pub const SOUND_ID: &str = "jukebox-sound";
pub const FILTER_ID: &str = "jukebox-filter";
pub const RENAME_ID: &str = "jukebox-rename";
/// How long after its start a radio surely has its own queue.
const SETTLED: Duration = Duration::from_secs(2);
const SEARCH_DELAY: Duration = Duration::from_millis(400);
/// The most songs one play request names. Playlists and albums have no limit, because Spotify gets their URI.
pub const PLAY_MAX: usize = 100;

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        let ctx = &cc.egui_ctx;
        theme::install(ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let refresh = auth::load().filter(|_| !opts.demo && !settings.client_id.is_empty());
        let guide = opts.page == Some(Page::Connect);
        let connected = opts.demo && !guide || refresh.is_some();
        let (tx, events) = mpsc::channel();
        let cmd = if opts.demo {
            demo::spawn(ctx.clone(), tx)
        } else {
            player::spawn(ctx.clone(), refresh.map(|r| Api::new(&settings.client_id, r)), tx)
        };
        let mut app = App {
            demo: opts.demo,
            client_id: settings.client_id.clone(),
            settings,
            page: Page::Now,
            back: Vec::new(),
            cmd,
            events,
            connected,
            name: String::new(),
            signing: None,
            has_key: false,
            opened_dashboard: false,
            sound: Sound::still(if opts.demo && connected { State::Ready } else { State::Off }),
            sound_key: String::new(),
            signed: mpsc::channel(),
            now: Now::default(),
            queue: Queue::default(),
            show_played: false,
            radio: None,
            devices: Vec::new(),
            playlists: Vec::new(),
            kept: if opts.demo { Vec::new() } else { kept::load() },
            opened: HashMap::new(),
            artists: HashMap::new(),
            lists: HashMap::new(),
            home: Home::default(),
            mixes: if opts.demo { demo::mixes() } else { Mixes::load() },
            fresh: if opts.demo { demo::fresh() } else { Fresh::load() },
            drops: if opts.demo { demo::drops() } else { Drops::load() },
            wants: None,
            looking: None,
            look_error: None,
            sorting: None,
            sort_error: None,
            renaming: None,
            left: String::new(),
            saved: HashSet::new(),
            search: Search::default(),
            focus_query: false,
            pick: None,
            reveal: false,
            scroll: (0.0, 0.0),
            picker: None,
            waiting: None,
            unmute: 50,
            covers: Covers::new(ctx),
            logo: art::spotify(ctx),
            system_palette: theme::detect_system(),
            applied: None,
            bug: Default::default(),
            toast: None,
            show_keys: false,
        };
        app.show_mixes();
        app.show_fresh();
        if connected {
            app.send(Cmd::LoadPlaylists);
            if !app.mixes.list.is_empty() {
                app.sort(false);
            }
        }
        app.has_key = !app.client_id.is_empty();
        app.open(opts.page.unwrap_or(match connected {
            true => Page::Home,
            false if app.settings.skip_guide => Page::Now,
            false => Page::Connect,
        }));
        if app.settings.sound && connected {
            app.start_sound(ctx, None);
        }
        app
    }

    fn start_sound(&mut self, ctx: &egui::Context, key: Option<String>) {
        let s = &self.settings;
        let tune = Tune { loudness: s.loudness.clone(), exclusive: s.exclusive, volume: s.volume };
        // The old player has to stop first, because both use one folder.
        self.sound = Sound::still(State::Off);
        self.sound = Sound::start(ctx.clone(), key, tune, self.cmd.clone());
    }

    /// Saves how the player on this computer sounds, and starts it again.
    pub fn retune(&mut self, ctx: &egui::Context) {
        self.save();
        if !self.demo && self.sound.state() == State::Ready {
            self.start_sound(ctx, None);
        }
    }

    /// Sends a command, and shows its effect at once.
    pub fn send(&mut self, c: Cmd) {
        if c == Cmd::Next {
            self.count_next();
        }
        if matches!(c, Cmd::Start(_) | Cmd::Device(_)) {
            self.radio = None;
        }
        self.now.apply(&c);
        let _ = self.cmd.send(c);
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or_else(|| match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    pub fn set_theme(&mut self, c: Choice) {
        self.settings.theme = c;
        self.save();
    }

    pub fn save(&self) {
        if !self.demo {
            self.settings.save();
        }
    }

    // Sign-in

    pub fn connect(&mut self, ctx: &egui::Context) {
        let id = self.client_id.trim().to_string();
        if self.demo {
            (self.connected, self.name) = (true, "Demo".into());
            self.open(Page::Home);
            return self.open(Page::Connect);
        }
        // Spotify's client ids are 32 hex digits. This catches a pasted client secret label or URL.
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return self.toast(false, "Not a client id", "it has 32 letters and digits, on your app's page at Spotify");
        }
        self.settings.client_id = id.clone();
        self.save();
        // The old wait has to let go of the port first.
        self.signing = None;
        match auth::start(&id, self.wants.is_some() || self.drops.any(), ctx.clone(), self.signed.0.clone()) {
            Ok(p) => self.signing = Some(p),
            Err(e) => self.toast(false, "Cannot start the sign-in", &e),
        }
    }

    pub fn open_dashboard(&mut self) {
        self.opened_dashboard = true;
        if self.demo {
            self.toast(true, "Demo", "this opens Spotify's page in the browser");
        } else {
            auth::open_url(auth::DASHBOARD);
        }
    }

    pub fn open_song(&mut self, t: &Track) {
        if self.demo {
            self.toast(true, "Demo", "this opens the song in Spotify");
        } else if let Some(id) = t.uri.strip_prefix("spotify:track:") {
            auth::open_url(&format!("https://open.spotify.com/track/{id}"));
        }
    }

    /// Closes the guide, also for the next starts. Settings opens it again.
    pub fn skip_guide(&mut self) {
        if self.connected {
            return self.open(Page::Home);
        }
        self.signing = None;
        self.settings.skip_guide = true;
        self.save();
        self.open(Page::Now);
    }

    /// Takes the key from the guide and starts the player on this computer.
    pub fn set_up_sound(&mut self, ctx: &egui::Context) {
        let key = std::mem::take(&mut self.sound_key).trim().to_string();
        if self.demo {
            self.sound = Sound::pretend(ctx.clone());
        } else if key.is_empty() {
            self.toast(false, "No key", "make it on Spotify's page, and paste it here");
        } else {
            self.settings.sound = true;
            self.save();
            self.start_sound(ctx, Some(key));
        }
    }

    pub fn stop_sound(&mut self) {
        self.sound = Sound::still(State::Off);
        self.settings.sound = false;
        self.save();
    }

    fn take_sign_in(&mut self, ctx: &egui::Context) {
        let Ok(outcome) = self.signed.1.try_recv() else { return };
        self.signing = None;
        let wants = self.wants.take();
        match outcome.map(|t| t.refresh) {
            Ok(Some(refresh)) => {
                auth::save(&refresh);
                self.drops.allowed = wants.is_some() || self.drops.any();
                self.drops.save();
                self.restart(ctx, Some(refresh));
                self.send(Cmd::LoadPlaylists);
                self.toast(true, "Connected to Spotify", "");
                // The home page loads behind the guide.
                self.open(Page::Home);
                if self.settings.sound {
                    self.start_sound(ctx, None);
                }
                if let Some(list) = wants {
                    self.drops.turn(&list, true);
                    self.open(Page::List(list));
                } else if !self.settings.sound {
                    self.open(Page::Connect);
                }
            }
            Ok(None) => self.toast(false, "Not connected", "Spotify sent no refresh token"),
            Err(e) => self.toast(false, "Not connected", &e),
        }
    }

    /// Forgets the sign-in and everything that came with it, also the mixes.
    pub fn disconnect(&mut self, ctx: &egui::Context) {
        self.mixes.forget();
        self.fresh.forget();
        self.drops.stop();
        if self.demo {
            (self.connected, self.name) = (false, String::new());
            self.show_fresh();
            return self.show_mixes();
        }
        near::forget();
        self.sign_out(ctx);
    }

    fn sign_out(&mut self, ctx: &egui::Context) {
        self.sound = Sound::still(State::Off);
        auth::forget();
        self.restart(ctx, None);
    }

    fn restart(&mut self, ctx: &egui::Context, refresh: Option<String>) {
        self.connected = refresh.is_some();
        self.name.clear();
        self.now = Now::default();
        self.queue = Queue::default();
        self.radio = None;
        self.devices.clear();
        self.playlists.clear();
        self.opened.clear();
        self.artists.clear();
        self.lists.clear();
        (self.sorting, self.sort_error) = (None, None);
        (self.looking, self.look_error) = (None, None);
        self.home = Home::default();
        self.saved.clear();
        self.show_mixes();
        self.show_fresh();
        self.search = Search::default();
        self.covers = Covers::new(ctx);
        let (tx, events) = mpsc::channel();
        self.events = events;
        self.cmd = player::spawn(ctx.clone(), refresh.map(|r| Api::new(&self.settings.client_id, r)), tx);
    }

    // Pages and lists

    pub fn open(&mut self, page: Page) {
        if let Page::List(key) = &page {
            let key = key.clone();
            if self.connected && !self.lists.contains_key(&key) {
                self.load(&key, 0);
            }
        }
        if let Page::Artist(uri) = &page
            && !self.artists.get(uri).is_some_and(|a| a.albums.is_some())
        {
            self.send(Cmd::LoadArtist(uri.clone()));
        }
        if page == Page::Home && self.connected && !self.home.asked {
            self.home.asked = true;
            self.send(Cmd::LoadHome);
        }
        if page == Page::Search {
            self.focus_query = true;
        }
        if page != self.page {
            // Only here, so that the songs do not move while the person looks at them.
            if page == Page::List(fresh::KEY.into()) {
                self.show_fresh();
            }
            self.pick = None;
            self.scroll.0 = 0.0;
            self.back.clear();
            self.renaming = None;
        }
        self.page = page;
    }

    /// Opens an album, a playlist, a podcast or an artist, with a way back to this page.
    pub fn open_inside(&mut self, c: Collection) {
        let uri = c.uri.clone();
        let empty = uri.is_empty();
        let page = if kind(&uri) == "artist" { Page::Artist(uri) } else { Page::List(uri) };
        if empty || page == self.page {
            return;
        }
        match &page {
            Page::Artist(uri) => {
                self.artists.entry(uri.clone()).or_insert_with(|| Artist { who: c, ..Default::default() });
            }
            _ => {
                self.opened.insert(c.uri.clone(), c);
            }
        }
        let mut back = std::mem::take(&mut self.back);
        back.push(self.page.clone());
        self.open(page);
        self.back = back;
    }

    pub fn open_artist(&mut self, t: &Track) {
        self.open_inside(Collection { uri: t.artist_uri.clone(), name: t.artist.clone(), ..Default::default() });
    }

    /// The album of a song, or the podcast of an episode.
    pub fn open_album(&mut self, t: &Track) {
        let (uri, by, art) = (t.album_uri.clone(), t.artists.clone(), t.art.clone());
        let name = if kind(&uri) == "show" { t.artists.clone() } else { t.album.clone() };
        self.open_inside(Collection { uri, name, by, art, ..Default::default() });
    }

    /// Goes back to the page before. False when there is none.
    pub fn go_back(&mut self) -> bool {
        let mut back = std::mem::take(&mut self.back);
        let Some(page) = back.pop() else { return false };
        self.open(page);
        (self.back, self.focus_query) = (back, false);
        true
    }

    /// The lists of the sidebar: the kept ones, then the person's playlists.
    pub fn sidebar(&self) -> Vec<Collection> {
        self.kept.iter().chain(&self.playlists).cloned().collect()
    }

    /// Whether the person can keep the list in the sidebar. The playlists on Spotify are there already.
    pub fn can_keep(&self, key: &str) -> bool {
        matches!(kind(key), "playlist" | "album" | "show") && self.playlists.iter().all(|p| p.uri != key)
    }

    pub fn is_kept(&self, key: &str) -> bool {
        self.kept.iter().any(|k| k.uri == key)
    }

    pub fn toggle_kept(&mut self, key: &str) {
        if self.is_kept(key) {
            // The open page still needs the name.
            self.kept.iter().filter(|k| k.uri == key).for_each(|k| {
                self.opened.entry(key.into()).or_insert_with(|| k.clone());
            });
            self.kept.retain(|k| k.uri != key);
        } else if let Some(c) = self.collection(key).cloned() {
            self.kept.push(c);
        }
        if !self.demo {
            kept::save(&self.kept);
        }
    }

    /// The playlists and albums that played last, each once. An album stands in for a list that is not the person's.
    pub fn recent(&self) -> Option<Vec<Collection>> {
        let mut out: Vec<Collection> = Vec::new();
        for (from, album) in self.home.recent.as_ref()? {
            let c = if from == LIKED {
                Collection { uri: LIKED.into(), name: "Liked songs".into(), ..Default::default() }
            } else {
                self.playlists.iter().find(|p| p.uri == *from).unwrap_or(album).clone()
            };
            if !c.uri.is_empty() && out.iter().all(|o| o.uri != c.uri) {
                out.push(c);
            }
        }
        Some(out)
    }

    /// Opens a thing on the home page, or plays it.
    pub fn take(&mut self, spot: Spot, play: bool) {
        match spot {
            Spot::Song(_, uris) => self.send(Cmd::Start(Start { uris, ..Default::default() })),
            Spot::Tile(c) if play && c.uri != LIKED => self.play_all(&c.uri),
            Spot::Tile(c) => self.open_inside(c),
        }
    }

    fn load(&mut self, key: &str, offset: usize) {
        let l = self.lists.entry(key.into()).or_default();
        (l.loading, l.error) = (true, None);
        self.send(Cmd::Load { key: key.into(), offset });
    }

    /// Loads the next page when the end of what has loaded comes near.
    pub fn load_more(&mut self, key: &str, last_row: usize) {
        let Some(l) = self.lists.get(key) else { return };
        let have = l.tracks.len();
        if !l.loading && l.error.is_none() && have < l.total && last_row + 20 >= have {
            self.load(key, have);
        }
    }

    pub fn reload(&mut self) {
        if !self.connected {
            return;
        }
        self.send(Cmd::LoadPlaylists);
        if self.page == Page::Home {
            self.home = Home::default();
            self.open(Page::Home);
        }
        match self.page.clone() {
            Page::Mixes => self.sort(false),
            Page::List(key) if mixes::number(&key).is_some() => self.sort(false),
            Page::List(key) if key == fresh::KEY => self.look_more(),
            Page::List(key) if drops::list(&key).is_some() => {}
            Page::Artist(uri) => self.send(Cmd::LoadArtist(uri)),
            Page::List(key) => {
                self.lists.remove(&key);
                self.load(&key, 0);
            }
            _ => {}
        }
    }

    // Mixes

    /// Makes the mixes from all liked songs and playlists, or only finds the mix of the new songs.
    pub fn sort(&mut self, all: bool) {
        if self.sorting.is_some() || !self.connected {
            return;
        }
        // Without a real mix, a new song has no place to go. So the first songs that come later start a full sort.
        let all = all || self.mixes.list.iter().all(|m| m.loose);
        (self.sorting, self.sort_error) = (Some("Looking for new songs".into()), None);
        let (known, lists) = (self.mixes.known(), self.mixes.lists.clone());
        self.send(Cmd::Sort { known, mixes: self.mixes.artists(), loose: self.mixes.loose(), lists, all });
    }

    /// Looks for new songs next to the artists the person likes, in playlists that other people made.
    fn look(&mut self) {
        if self.looking.is_some() || !self.connected {
            return;
        }
        let loose = self.mixes.loose().into_iter().map(|t| t.artist).collect();
        let artists = self.fresh.due(&self.mixes.taste(), &loose);
        if artists.is_empty() {
            return;
        }
        (self.looking, self.look_error) = (Some("Looking for playlists with your artists".into()), None);
        self.send(Cmd::Look(artists));
    }

    fn look_today(&mut self) {
        if !self.fresh.is_new() {
            self.look();
        }
    }

    pub fn look_more(&mut self) {
        self.look();
        if self.looking.is_none() {
            self.toast(true, "Nothing more to look at", "all your artists had a look this month");
        }
    }

    /// Picks the new songs again, and copies them to the lists.
    fn show_fresh(&mut self) {
        let known = self.mixes.known();
        self.fresh.pick(&self.mixes.taste(), &known);
        self.list_fresh();
    }

    fn list_fresh(&mut self) {
        let tracks: Vec<Track> = self.fresh.picks.iter().map(|(t, _)| t.clone()).collect();
        self.lists.insert(fresh::KEY.into(), Songs { total: tracks.len(), tracks, ..Default::default() });
    }

    /// Takes a new song away for good.
    pub fn not_for_me(&mut self, t: &Track) {
        self.fresh.drop(t);
        self.list_fresh();
        self.pick = self.pick.map(|i| i.min(self.fresh.picks.len().saturating_sub(1)));
        self.toast(true, &format!("{} is gone", t.name), "less by this artist comes up now");
    }

    /// Copies the mixes to the lists, where the pages find them.
    fn show_mixes(&mut self) {
        self.lists.retain(|k, _| mixes::number(k).is_none());
        for (i, m) in self.mixes.list.iter().enumerate() {
            let tracks: Vec<Track> = m.songs.iter().map(|s| s.track.clone()).collect();
            self.saved.extend(m.songs.iter().filter(|s| s.liked).map(|s| s.track.uri.clone()));
            self.lists.insert(mixes::key(i), Songs { total: tracks.len(), tracks, ..Default::default() });
        }
    }

    /// Whether so much of the song played that it counts as heard.
    fn heard(&self) -> bool {
        self.now.track.as_ref().is_some_and(|t| t.ms > 0 && self.now.position() * 5 >= t.ms * 4)
    }

    /// The person pressed Next: the song that plays gets a lower score, or a higher one near its end.
    fn count_next(&mut self) {
        let Some(t) = self.now.track.clone().filter(|t| t.uri != self.left) else { return };
        self.left = t.uri.clone();
        let heard = self.heard();
        self.fresh.count(&t, (!heard).then(|| self.now.position()));
        if heard {
            self.mixes.played(&t);
        } else {
            if self.mixes.skipped(&t, self.now.position()) {
                self.toast(true, &format!("{} rests now", t.name), "you skipped it a lot. X on it brings it back");
            }
            let list = self.now.context.clone();
            if self.drops.is_on(&list) && self.mixes.tired(&t) {
                self.send(Cmd::Drop { list, track: t });
            }
        }
        self.show_mixes();
    }

    // Playlists that lose skipped songs

    /// Whether the playlist can lose songs: it is the person's own, and the sort has read its songs.
    pub fn can_drop(&self, key: &str) -> bool {
        kind(key) == "playlist" && self.mixes.lists.contains_key(key)
    }

    /// Turns it on or off for a playlist. The first time, Spotify has to ask the person.
    pub fn toggle_drops(&mut self, ctx: &egui::Context, list: &str) {
        let on = !self.drops.is_on(list);
        if !on || self.drops.allowed {
            return self.drops.turn(list, on);
        }
        self.wants = Some(list.into());
        self.connect(ctx);
        if self.signing.is_some() {
            self.toast(true, "Agree in the browser", "Spotify asks if Jukebox may change your playlists");
        }
    }

    /// Opens the songs that left a playlist.
    pub fn open_dropped(&mut self, list: &str) {
        self.list_dropped(list);
        self.open_inside(Collection { uri: drops::key(list), ..Default::default() });
    }

    fn list_dropped(&mut self, list: &str) {
        let tracks: Vec<Track> = self.drops.from(list).map(|g| g.track.clone()).collect();
        self.lists.insert(drops::key(list), Songs { total: tracks.len(), tracks, ..Default::default() });
    }

    pub fn put_back(&mut self, list: &str, t: &Track) {
        let gone = self.drops.from(list).find(|g| g.track.uri == t.uri).cloned();
        if let Some(g) = gone {
            self.send(Cmd::PutBack(g));
        }
    }

    fn dropped(&mut self, g: Gone) {
        if let Some(l) = self.lists.get_mut(&g.list) {
            l.tracks.retain(|t| t.uri != g.track.uri);
            l.total = l.total.saturating_sub(1);
        }
        let from = self.collection(&g.list).map_or("the playlist".into(), |c| c.name.clone());
        self.toast(
            true,
            &format!("{} left {from}", g.track.name),
            "you skipped it a lot. The playlist can take it back",
        );
        let list = g.list.clone();
        self.drops.add(g);
        self.list_dropped(&list);
    }

    fn is_back(&mut self, g: Gone) {
        self.drops.back(&g.list, &g.track.uri);
        self.list_dropped(&g.list);
        self.pick = None;
        // The playlist loads again when it shows next.
        self.lists.remove(&g.list);
        // With its old score, the next skip would take it out again.
        if self.mixes.tired(&g.track) {
            self.mixes.wake(&g.track);
            self.show_mixes();
        }
        self.toast(true, &g.track.name, "is back in the playlist");
    }

    /// Another song plays: the old one ended by itself, or somebody picked a new one.
    fn count_end(&mut self, next: &Now) {
        let Some(old) = self.now.track.clone() else { return };
        if next.track.as_ref().is_some_and(|t| t.uri == old.uri) {
            return;
        }
        if std::mem::take(&mut self.left) != old.uri && self.heard() {
            self.fresh.count(&old, None);
            self.mixes.played(&old);
            self.show_mixes();
        }
    }

    /// Takes a song out of its mix, or brings it back.
    pub fn toggle_rest(&mut self, t: &Track) {
        let (title, detail) = match self.mixes.toggle_rest(t) {
            true => ("Out of the mix", "it stays on Spotify"),
            false => ("Back in the mix", "it starts with a score of 50"),
        };
        self.show_mixes();
        self.toast(true, title, detail);
    }

    pub fn rename(&mut self, i: usize) {
        let name = self.renaming.take().unwrap_or_default().trim().to_string();
        if let Some(m) = self.mixes.list.get_mut(i).filter(|_| !name.is_empty()) {
            m.name = name;
            self.mixes.save();
        }
    }

    // Radio

    /// Plays a song, and then what Spotify picks to go with it.
    pub fn play_radio(&mut self, t: &Track) {
        self.start_radio(t.clone(), None);
    }

    /// Plays a song of a mix, and then new songs like it.
    pub fn play_mix_radio(&mut self, i: usize) {
        if let Some(t) = self.mixes.list.get(i).and_then(|m| m.order().into_iter().next()) {
            self.start_radio(t, Some(i));
        }
    }

    fn start_radio(&mut self, seed: Track, mix: Option<usize>) {
        if kind(&seed.uri) != "track" {
            return self.toast(false, "No radio", "only songs have one");
        }
        if self.sound.state() != State::Ready {
            return self.toast(false, "Radio needs the sound on this computer", "set it up in Settings");
        }
        let same = self.now.track.as_ref().is_some_and(|t| t.uri == seed.uri);
        let ms = if same { self.now.position() } else { 0 };
        (self.queue, self.show_played) = (Queue::default(), false);
        self.send(Cmd::Radio { uri: seed.uri.clone(), ms });
        self.radio = Some(Radio { seed, mix, since: Instant::now(), learned: false });
        self.open(Page::Now);
    }

    /// Remembers which artists Spotify puts together, so that the mixes know where a new song goes.
    fn learn_radio(&mut self) {
        // Right after the start, the queue may still be the one from before.
        let Some(r) = self.radio.as_mut().filter(|r| !r.learned && r.since.elapsed() > SETTLED) else { return };
        let picked = self.queue.next.iter().zip(&self.queue.from).filter(|(_, f)| **f == Source::Radio);
        let songs: Vec<Track> = std::iter::once(&r.seed).chain(picked.map(|(t, _)| t)).cloned().collect();
        if songs.len() > 1 {
            r.learned = true;
            self.fresh.heard_radio(&r.seed, songs);
        }
    }

    /// Puts a song that the person liked in the radio of a mix into that mix.
    fn keep(&mut self, uri: &str) -> bool {
        let Some(i) = self.radio.as_ref().and_then(|r| r.mix) else { return false };
        let mut near = self.now.track.iter().chain(&self.queue.next).chain(&self.queue.before);
        let Some(t) = near.find(|t| t.uri == uri).cloned() else { return false };
        let seen = Seen { liked: [t.title()].into(), lists: self.mixes.lists.clone(), ..Default::default() };
        let name = t.name.clone();
        let mix = self.mixes.add(vec![(Some(i), t)], seen);
        self.show_mixes();
        self.toast(true, &name, &format!("is in your liked songs and in {mix}"));
        true
    }

    pub fn collection(&self, key: &str) -> Option<&Collection> {
        let listed = self.playlists.iter().chain(&self.kept).find(|p| p.uri == key);
        listed.or_else(|| self.opened.get(key))
    }

    /// The songs the page lists.
    pub fn tracks(&self) -> &[Track] {
        match &self.page {
            Page::Now if self.show_played => &self.queue.before,
            Page::Now => &self.queue.next,
            Page::Search if self.search.tab == 0 => &self.search.tracks,
            Page::List(key) => self.lists.get(key).map_or(&[], |l| &l.tracks),
            _ => &[],
        }
    }

    fn rows(&self) -> usize {
        match self.search.tab.checked_sub(1).filter(|_| self.page == Page::Search) {
            Some(i) => self.search.lists[i].len(),
            None => self.tracks().len(),
        }
    }

    /// Plays a row, or opens it when it is an album.
    pub fn activate(&mut self, row: usize) {
        if self.page == Page::Search
            && let Some(i) = self.search.tab.checked_sub(1)
            && let Some(c) = self.search.lists[i].get(row)
        {
            return self.open_inside(c.clone());
        }
        let Some(t) = self.tracks().get(row).cloned() else { return };
        if t.uri.is_empty() {
            return self.toast(false, "Not available", "Spotify removed this song");
        }
        match self.page.clone() {
            Page::Now if !self.show_played => self.send(Cmd::Skip(row + 1)),
            Page::List(key) if key.starts_with("spotify:") => {
                self.send(Cmd::Start(Start { context: Some(key), at: Some(t.uri), ..Default::default() }))
            }
            Page::List(key) => match mixes::number(&key).and_then(|i| self.mixes.list.get(i)) {
                Some(m) => {
                    let rest = m.order().into_iter().filter(|o| o.uri != t.uri);
                    self.play_songs(std::iter::once(t.clone()).chain(rest).collect())
                }
                None => self.play_songs(self.tracks()[row..].to_vec()),
            },
            _ => self.send(Cmd::Start(Start { uris: vec![t.uri], ..Default::default() })),
        }
        self.pick = Some(row);
    }

    /// Plays songs of a list that Spotify has no URI for.
    fn play_songs(&mut self, songs: Vec<Track>) {
        let uris: Vec<String> = songs.into_iter().map(|t| t.uri).filter(|u| !u.is_empty()).take(PLAY_MAX).collect();
        if !uris.is_empty() {
            self.send(Cmd::Start(Start { uris, ..Default::default() }));
        }
    }

    /// Plays a whole list from the top. A mix picks its own order.
    pub fn play_all(&mut self, key: &str) {
        if let Some(m) = mixes::number(key).and_then(|i| self.mixes.list.get(i)) {
            self.play_songs(m.order());
        } else if !key.starts_with("spotify:") {
            self.play_songs(self.lists.get(key).map_or(Vec::new(), |l| l.tracks.clone()));
        } else {
            self.send(Cmd::Start(Start { context: Some(key.into()), ..Default::default() }));
        }
    }

    pub fn toggle_play(&mut self) {
        self.send(if self.now.playing { Cmd::Pause } else { Cmd::Play });
    }

    pub fn seek_by(&mut self, ms: i64) {
        if let Some(len) = self.now.track.as_ref().map(|t| t.ms) {
            self.send(Cmd::Seek(self.now.position().saturating_add_signed(ms).min(len)));
        }
    }

    pub fn set_volume(&mut self, v: u8) {
        if self.now.volume.is_none() {
            return self.toast(false, "No volume control", "this device sets its own volume");
        }
        self.send(Cmd::Volume(v.min(100)));
    }

    pub fn toggle_mute(&mut self) {
        let v = self.now.volume.unwrap_or(0);
        if v > 0 {
            self.unmute = v;
        }
        self.set_volume(if v > 0 { 0 } else { self.unmute });
    }

    pub fn toggle_saved(&mut self, uri: &str) {
        if !self.connected {
            return self.toast(false, "Not saved", "connect Spotify in Settings first");
        }
        let on = !self.saved.contains(uri);
        self.set_saved(uri, on);
        self.send(Cmd::Save { uri: uri.into(), on });
    }

    fn set_saved(&mut self, uri: &str, on: bool) {
        if on {
            self.saved.insert(uri.into());
        } else {
            self.saved.remove(uri);
        }
    }

    pub fn enqueue(&mut self, t: Track) {
        if !t.uri.is_empty() {
            self.send(Cmd::Enqueue(t));
        }
    }

    pub fn open_picker(&mut self, kind: PickKind) {
        if !self.connected {
            return self.toast(false, "Not connected", "connect Spotify in Settings first");
        }
        self.waiting = None;
        if kind == PickKind::Devices {
            self.send(Cmd::LoadDevices);
        }
        let at = match kind {
            PickKind::Devices => self.devices.iter().position(|d| d.active).unwrap_or(0),
            PickKind::Playlists => 0,
        };
        self.picker = Some(Picker { kind, filter: String::new(), at });
    }

    /// The playlists the picker shows, after its filter.
    pub fn picked_playlists(&self) -> Vec<Collection> {
        let f = self.picker.as_ref().map(|p| p.filter.trim().to_lowercase()).unwrap_or_default();
        self.sidebar().into_iter().filter(|p| p.name.to_lowercase().contains(&f)).collect()
    }

    /// Takes the row of the picker, and closes it.
    pub fn choose(&mut self, row: usize) {
        let Some(kind) = self.picker.as_ref().map(|p| p.kind) else { return };
        match kind {
            PickKind::Devices => {
                let Some(d) = self.devices.get(row).cloned() else { return };
                self.toast(true, "Playing on", &d.name);
                let cmd = match self.waiting.take() {
                    Some(s) => Cmd::Start(Start { on: Some(d.id), ..s }),
                    None => Cmd::Device(d.id),
                };
                self.send(cmd);
            }
            PickKind::Playlists => {
                let Some(p) = self.picked_playlists().get(row).cloned() else { return };
                self.open(Page::List(p.uri));
            }
        }
        self.picker = None;
    }

    // Search

    /// Runs the query a moment after the last key press.
    pub fn query_changed(&mut self) {
        self.search.due = Some(Instant::now() + SEARCH_DELAY);
    }

    fn run_due_search(&mut self, ctx: &egui::Context) {
        let Some(due) = self.search.due else { return };
        let left = due.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.run_search();
        } else {
            ctx.request_repaint_after(left);
        }
    }

    pub fn run_search(&mut self) {
        let s = &mut self.search;
        s.due = None;
        let text = s.query.trim().to_string();
        if text == s.ran {
            return;
        }
        s.id += 1;
        s.ran = text.clone();
        s.error = None;
        s.waiting = !text.is_empty();
        self.pick = None;
        if text.is_empty() {
            s.tracks.clear();
            s.lists = Default::default();
        } else {
            let id = s.id;
            self.send(match link(&text) {
                Some(uri) => Cmd::Link { id, uri },
                None => Cmd::Find { id, text },
            });
        }
    }

    // Events

    fn take_events(&mut self, ctx: &egui::Context) {
        let events: Vec<Event> = self.events.try_iter().collect();
        for e in events {
            match e {
                Event::Now(n) => {
                    self.count_end(&n);
                    self.now = *n;
                    self.keep_volume();
                    self.name_kept();
                }
                Event::Queue(q) => {
                    self.queue = q;
                    self.learn_radio();
                }
                Event::Devices(d) => self.devices = d,
                Event::Playlists(p) => self.playlists = p,
                Event::Home(s) => match s {
                    Shelf::Recent(r) => self.home.recent = Some(r),
                    Shelf::Songs(s) => self.home.songs = Some(s),
                    Shelf::Artists(a) => self.home.artists = Some(a),
                    Shelf::Latest(a) => self.home.latest = Some(a),
                    Shelf::New(a) => self.home.new = Some(a),
                    Shelf::Spotify(a) => self.home.spotify = Some(a),
                },
                Event::HomeFailed(e) => self.home.error = Some(e),
                Event::Songs { key, offset, mut tracks, total } => {
                    // The songs of an album come without the album, and episodes without the podcast.
                    if let Some(a) = self.collection(&key).filter(|_| matches!(kind(&key), "album" | "show")).cloned() {
                        for t in tracks.iter_mut().filter(|t| !t.uri.is_empty()) {
                            (t.album, t.album_uri, t.art) = (a.name.clone(), key.clone(), a.art.clone());
                            if t.artists.is_empty() {
                                t.artists = a.name.clone();
                            }
                        }
                    }
                    if key == LIKED {
                        self.saved.extend(tracks.iter().map(|t| t.uri.clone()).filter(|u| !u.is_empty()));
                    }
                    let l = self.lists.entry(key).or_default();
                    if offset == l.tracks.len() {
                        // An empty page ends the list, also when the total says there is more.
                        l.total = if tracks.is_empty() { offset } else { total };
                        l.tracks.extend(tracks);
                    }
                    l.loading = false;
                }
                Event::SongsFailed { key, error } => {
                    let l = self.lists.entry(key).or_default();
                    (l.loading, l.error) = (false, Some(error));
                }
                Event::Found { id, tracks, lists } if id == self.search.id => {
                    let s = &mut self.search;
                    (s.tracks, s.lists, s.waiting) = (tracks, lists, false);
                }
                Event::Linked { id, to } if id == self.search.id => {
                    // Without the link in the field, Esc comes back to an empty search.
                    self.search = Search { id, ..Default::default() };
                    if self.page == Page::Search {
                        self.open_inside(to);
                    }
                }
                Event::Artist { who, albums, singles } => {
                    let uri = who.uri.clone();
                    self.artists.insert(uri, Artist { who, albums: Some(albums), singles: Some(singles), error: None });
                }
                Event::ArtistFailed { uri, error } => self.artists.entry(uri).or_default().error = Some(error),
                Event::FindFailed { id, error } if id == self.search.id => {
                    (self.search.waiting, self.search.error) = (false, Some(error));
                }
                Event::Found { .. } | Event::Linked { .. } | Event::FindFailed { .. } => {}
                Event::Saved { uri, on } => {
                    let changed = self.saved.contains(&uri) != on;
                    self.set_saved(&uri, on);
                    // The liked songs load again when they show next, unless the person looks at them now.
                    if changed && self.page != Page::List(LIKED.into()) {
                        self.lists.remove(LIKED);
                    }
                    if self.mixes.like(&uri, on) {
                        self.show_mixes();
                    }
                    let song = uri.starts_with("spotify:track:");
                    // Another release of a song in a mix is not new.
                    let known = self.mixes.known();
                    let twin = self.now.track.as_ref().is_some_and(|t| t.uri == uri && known.contains(&t.title()));
                    if on && song && !twin && !self.mixes.list.is_empty() && !known.contains(&uri) && !self.keep(&uri) {
                        self.sort(false);
                    }
                }
                Event::Sorting(text) => self.sorting = Some(text),
                Event::Sorted { groups, rest, seen } => {
                    self.sorting = None;
                    self.mixes.regroup(groups, rest, seen);
                    self.show_mixes();
                    // The numbers of the mixes are new.
                    if matches!(&self.page, Page::List(k) if mixes::number(k).is_some()) {
                        self.open(Page::Mixes);
                    }
                    let n = self.mixes.list.iter().filter(|m| !m.loose).count();
                    self.toast(
                        true,
                        "Your mixes are ready",
                        &if n == 1 { "1 mix".into() } else { format!("{n} mixes") },
                    );
                    self.look_today();
                }
                Event::Placed { songs, seen } => {
                    self.sorting = None;
                    let loose = songs.iter().all(|s| s.0.is_none());
                    let (n, first) = (songs.len(), songs.first().map(|s| s.1.name.clone()).unwrap_or_default());
                    let mix = self.mixes.add(songs, seen);
                    if n > 0 {
                        self.show_mixes();
                        match n {
                            1 if loose => self.toast(true, &first, "fits no mix yet"),
                            1 => self.toast(true, &first, &format!("went to {mix}")),
                            _ => self.toast(true, &format!("{n} new songs"), "went to your mixes"),
                        }
                    }
                    self.look_today();
                }
                Event::Looked { artist, lists } => {
                    self.looking = Some(format!("Looked at playlists with {artist}"));
                    self.fresh.looked(&artist, lists);
                }
                Event::LookEnded(error) => {
                    (self.looking, self.look_error) = (None, error);
                    self.show_fresh();
                    // The playlists may also show where a waiting song goes.
                    if self.look_error.is_none() && !self.mixes.loose().is_empty() {
                        self.sort(false);
                    }
                }
                Event::Dropped(g) => self.dropped(g),
                Event::PutBack(g) => self.is_back(g),
                Event::SortFailed(e) => (self.sorting, self.sort_error) = (None, Some(e)),
                Event::Name(n) => self.name = n,
                Event::SignedOut => {
                    if self.connected {
                        self.sign_out(ctx);
                        self.toast(false, "Spotify ended the sign-in", "connect again in Settings");
                    }
                }
                Event::NoDevice(start) => {
                    self.open_picker(PickKind::Devices);
                    self.waiting = start;
                    self.toast(false, "Nothing plays yet", "pick the device to play on");
                }
                Event::Done { title, detail } => self.toast(true, &title, &detail),
                Event::Failed { title, detail } => self.toast(false, &title, &detail),
            }
        }
    }

    /// The player on this computer starts with the volume it had last.
    fn keep_volume(&mut self) {
        let here = self.now.device.as_ref().is_some_and(|d| d.name == sound::device_name());
        if let Some(v) = self.now.volume.filter(|v| here && *v != self.settings.volume) {
            self.settings.volume = v;
            self.save();
        }
    }

    /// Takes the name and the cover of a kept list from the player. For Discover Weekly and others only it knows them.
    fn name_kept(&mut self) {
        let Some(from) = self.now.from.as_ref().filter(|_| !self.demo) else { return };
        let old = self.kept.iter_mut().find(|k| k.uri == from.uri);
        if let Some(k) = old.filter(|k| k.name != from.name) {
            let art = if from.art.mid.is_empty() { k.art.clone() } else { from.art.clone() };
            (k.name, k.art) = (from.name.clone(), art);
            kept::save(&self.kept);
        }
    }

    pub fn toast(&mut self, ok: bool, title: &str, detail: &str) {
        self.toast = Some(Toast { ok, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    // Keys

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() || egui::Popup::is_any_open(ctx) {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let plain = |k: K| press(k, Modifiers::NONE);
        if self.show_keys {
            if plain(K::Escape) || plain(K::F1) || plain(K::Questionmark) {
                self.show_keys = false;
            }
            return;
        }
        if self.picker.is_some() {
            return self.picker_keys(ctx);
        }
        if plain(K::F1) {
            self.show_keys = true;
        }
        for (k, page) in [
            (K::Num1, Page::Home),
            (K::Num2, Page::Now),
            (K::Num3, Page::Search),
            (K::Num4, Page::List(LIKED.into())),
            (K::Num5, Page::Mixes),
            (K::Num6, Page::Settings),
        ] {
            if press(k, Modifiers::COMMAND) {
                self.open(page);
            }
        }
        if press(K::F, Modifiers::COMMAND) {
            self.open(Page::Search);
        }
        if press(K::R, Modifiers::COMMAND) || plain(K::F5) {
            self.reload();
        }
        let query = Id::unique(QUERY_ID);
        let focused = ctx.memory(|m| m.focused());
        if focused == Some(query) {
            if plain(K::ArrowDown) && self.rows() > 0 {
                (self.pick, self.reveal) = (Some(0), true);
                ctx.memory_mut(|m| m.surrender_focus(query));
            }
            return;
        }
        if [CLIENT_ID, SOUND_ID, RENAME_ID].iter().any(|id| focused == Some(Id::unique(id))) {
            return;
        }
        // Tab moves between the buttons. There Space and Enter press the button.
        if let Some(id) = focused {
            if ctx.input(|i| i.key_pressed(K::Space) || i.key_pressed(K::Enter)) {
                return;
            }
            if ctx.input(|i| i.key_pressed(K::Escape) || i.key_pressed(K::ArrowDown) || i.key_pressed(K::ArrowUp)) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
        }
        if plain(K::Questionmark) {
            self.show_keys = true;
        }
        // The guide takes Enter itself, and the other keys do nothing there.
        if self.page == Page::Connect {
            return;
        }
        if plain(K::Slash) {
            self.open(Page::Search);
        }
        if plain(K::P) {
            self.open_picker(PickKind::Playlists);
        }
        if plain(K::D) {
            self.open_picker(PickKind::Devices);
        }
        if matches!(self.page, Page::Home | Page::Mixes | Page::Artist(_)) {
            self.home_keys(ctx);
        }
        self.player_keys(ctx);
        self.row_keys(ctx);
    }

    fn picker_keys(&mut self, ctx: &egui::Context) {
        let plain = |k: K| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let rows = match self.picker.as_ref().map(|p| p.kind) {
            Some(PickKind::Devices) => self.devices.len(),
            _ => self.picked_playlists().len(),
        };
        if plain(K::Escape) {
            self.picker = None;
            return;
        }
        let Some(p) = &mut self.picker else { return };
        if plain(K::ArrowDown) && p.at + 1 < rows {
            p.at += 1;
        }
        if plain(K::ArrowUp) {
            p.at = p.at.saturating_sub(1);
        }
        p.at = p.at.min(rows.saturating_sub(1));
        let at = p.at;
        if plain(K::Enter) {
            self.choose(at);
        }
    }

    /// The arrows and Enter on the home page and among the mixes. Left and right still seek while nothing is selected.
    fn home_keys(&mut self, ctx: &egui::Context) {
        let count = self.home.grid.iter().map(Vec::len).sum::<usize>();
        if count == 0 {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let plain = |k: K| !ctx.input(|i| i.modifiers.any()) && press(k, Modifiers::NONE);
        let go = |app: &mut App, dx: isize, dy: isize| {
            app.pick = Some(app.pick.map_or(0, |i| step(&app.home.grid, i.min(count - 1), dx, dy)));
            app.reveal = true;
        };
        for (k, dy) in [(K::ArrowDown, 1), (K::J, 1), (K::ArrowUp, -1), (K::K, -1)] {
            if plain(k) {
                go(self, 0, dy);
            }
        }
        for (k, dx) in [(K::ArrowRight, 1), (K::ArrowLeft, -1)] {
            if self.pick.is_some() && plain(k) {
                go(self, dx, 0);
            }
        }
        let play = press(K::Enter, Modifiers::SHIFT);
        if (play || plain(K::Enter))
            && let Some(i) = self.pick
            && let Some((_, spot)) = self.home.grid.iter().flatten().nth(i).cloned()
        {
            self.take(spot, play);
        }
    }

    fn player_keys(&mut self, ctx: &egui::Context) {
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let plain = |k: K| press(k, Modifiers::NONE);
        if press(K::ArrowRight, Modifiers::COMMAND) || plain(K::N) {
            self.send(Cmd::Next);
        }
        if press(K::ArrowLeft, Modifiers::COMMAND) || plain(K::B) {
            self.send(Cmd::Prev);
        }
        for (k, step) in [(K::ArrowRight, 5000), (K::ArrowLeft, -5000)] {
            if press(k, Modifiers::SHIFT) {
                self.seek_by(step * 6);
            } else if plain(k) {
                self.seek_by(step);
            }
        }
        if plain(K::Space) {
            self.toggle_play();
        }
        let volume = self.now.volume.unwrap_or(0);
        if plain(K::Plus) || plain(K::Equals) {
            self.set_volume(volume + 5);
        }
        if plain(K::Minus) {
            self.set_volume(volume.saturating_sub(5));
        }
        if plain(K::M) {
            self.toggle_mute();
        }
        if plain(K::S) {
            self.send(Cmd::Shuffle(!self.now.shuffle));
        }
        if plain(K::R) {
            self.send(Cmd::Repeat(self.now.repeat.next()));
        }
    }

    fn row_keys(&mut self, ctx: &egui::Context) {
        let plain = |k: K| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let rows = self.rows();
        for (k, step) in [
            (K::ArrowDown, 1),
            (K::J, 1),
            (K::ArrowUp, -1),
            (K::K, -1),
            (K::Home, -100_000),
            (K::End, 100_000),
            (K::PageDown, 8),
            (K::PageUp, -8),
        ] {
            if !plain(k) || rows == 0 {
                continue;
            }
            // Up from the first result goes back to typing.
            if self.page == Page::Search && self.pick == Some(0) && step == -1 {
                (self.pick, self.focus_query) = (None, true);
                return;
            }
            self.pick = Some(match self.pick {
                None => (step.max(1) - 1).min(rows as isize - 1) as usize,
                Some(i) => (i as isize + step).clamp(0, rows as isize - 1) as usize,
            });
            self.reveal = true;
        }
        if self.page == Page::Search && plain(K::A) {
            self.search.tab = (self.search.tab + 1) % (self.search.lists.len() + 1);
            self.pick = (self.rows() > 0).then_some(0);
        }
        if self.page == Page::Now && plain(K::A) {
            (self.show_played, self.pick) = (!self.show_played, None);
        }
        if plain(K::Escape) || plain(K::Backspace) {
            if !self.go_back() && self.page == Page::Search && self.pick.is_some() {
                self.focus_query = true;
            }
            self.pick = None;
            return;
        }
        if plain(K::Enter)
            && let Some(i) = self.pick
        {
            return self.activate(i);
        }
        // Without a selected row, these work on the song that plays.
        let row = self.pick.and_then(|i| match self.home.grid.iter().flatten().nth(i) {
            Some((_, Spot::Song(t, _))) if matches!(self.page, Page::Home | Page::Artist(_)) => Some(t.clone()),
            _ => self.tracks().get(i).cloned(),
        });
        let mix = if let Page::List(key) = &self.page { mixes::number(key) } else { None };
        if let Some(i) = mix.filter(|_| row.is_none())
            && plain(K::F)
        {
            return self.play_mix_radio(i);
        }
        let Some(t) = row.clone().or(self.now.track.clone()) else { return };
        if plain(K::F) {
            return self.play_radio(&t);
        }
        if mix.is_some() && row.is_some() && plain(K::X) {
            return self.toggle_rest(&t);
        }
        if self.page == Page::List(fresh::KEY.into()) && row.is_some() && plain(K::X) {
            return self.not_for_me(&t);
        }
        if let Page::List(key) = self.page.clone()
            && let Some(list) = drops::list(&key)
            && row.is_some()
            && plain(K::X)
        {
            return self.put_back(list, &t);
        }
        if plain(K::L) {
            self.toggle_saved(&t.uri);
        }
        if plain(K::G) {
            return self.open_artist(&t);
        }
        if plain(K::H) {
            return self.open_album(&t);
        }
        if plain(K::Q) && row.is_some() {
            self.enqueue(t);
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 3.0 } else { 6.0 };
        if age > life {
            self.toast = None;
            return;
        }
        if age < 0.12 || age > life - 0.3 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let enter = 1.0 - (1.0 - (age / 0.12).clamp(0.0, 1.0)).powi(3);
        let alpha = ((life - age) / 0.3).clamp(0.0, 1.0) * enter;
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -88.0 + 8.0 * (1.0 - enter)))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                            let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                            parts::icon(ui.painter(), r.center(), ic, 15.0, c);
                            ui.label(
                                egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0)).color(t.text),
                            );
                            if !toast.detail.is_empty() {
                                let d = egui::RichText::new(&toast.detail)
                                    .font(theme::font(W::Medium, 12.0))
                                    .color(t.subtle);
                                ui.label(d);
                            }
                        });
                    },
                );
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        crate::theme::window::title_bar(ui, &t, "Jukebox");
        self.take_events(&ctx);
        self.take_sign_in(&ctx);
        self.run_due_search(&ctx);
        self.covers.take(&ctx);
        self.keys(&ctx);
        egui::Frame::NONE.fill(t.base).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        self.bug.show(&ctx, &t);
        self.show_toast(&ctx, &t);
        if self.now.playing {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
