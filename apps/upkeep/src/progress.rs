use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Prepare,
    Download,
    Build,
    Verify,
    Install,
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    Fetching,
    Fetched,
    Building,
    /// An AUR package that is built and waits for its install.
    Built,
    Installing,
    Done,
}

impl State {
    pub fn active(self) -> bool {
        matches!(self, State::Fetching | State::Building | State::Installing)
    }
}

const FETCHED: f32 = 0.6;
const BUILT: f32 = 0.9;

const PREPARE: f32 = 0.08;
const HOOKS: f32 = 0.04;

fn creep(since: Instant, half: f32) -> f32 {
    let t = since.elapsed().as_secs_f32();
    t / (t + half)
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub base: String,
    pub aur: bool,
    pub state: State,
    got: f32,
    pub since: Instant,
}

impl Item {
    pub fn new(name: &str, base: &str, aur: bool) -> Item {
        Item { name: name.into(), base: base.into(), aur, state: State::Waiting, got: 0.0, since: Instant::now() }
    }

    fn set(&mut self, state: State) {
        if self.state != state {
            self.state = state;
            self.since = Instant::now();
        }
    }

    pub fn fraction(&self) -> f32 {
        let ready = if self.aur { BUILT } else { FETCHED };
        match self.state {
            State::Waiting => 0.0,
            State::Fetching => FETCHED * self.got.max(0.3 * creep(self.since, 10.0)),
            State::Fetched => FETCHED,
            State::Building => FETCHED + (BUILT - FETCHED) * creep(self.since, 15.0),
            State::Built => BUILT,
            State::Installing => ready + (1.0 - ready) * creep(self.since, 2.0),
            State::Done => 1.0,
        }
    }
}

/// One line of pacman's download bars in a terminal:
/// ` linux-7.3.6.arch1-1-x86_64   82.1 MiB  12.3 MiB/s 00:05 [#####-----]  56%`,
/// or the sum over all files: ` Total ( 3/12)   210.4 MiB  20.1 MiB/s 00:12 [###------]  31%`.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    /// The file without `.pkg.tar.zst`, like `linux-7.3.6.arch1-1-x86_64`, or `core` for a database.
    pub name: String,
    /// Bytes downloaded so far.
    pub done: u64,
    pub pct: u8,
    /// Bytes per second. 0 when pacman shows none.
    pub rate: u64,
    /// Seconds left, when pacman knows.
    pub eta: Option<u32>,
    /// `(k, n)` on the Total line: files done and all files.
    pub of: Option<(usize, usize)>,
    pub total: Option<u64>,
}

impl Bar {
    pub fn size(&self) -> Option<u64> {
        self.total.or((self.pct > 0).then(|| self.done * 100 / self.pct as u64))
    }
}

/// `None` for every line that is not a download bar.
pub fn parse_bar(line: &str) -> Option<Bar> {
    let l = line.trim();
    let pct: u8 = l.strip_suffix('%')?.rsplit(|c: char| c.is_whitespace() || c == ']').next()?.parse().ok()?;
    let open = l.rfind('[')?;
    let head = l[..open].trim_end();
    let t: Vec<&str> = head.split_whitespace().collect();
    let unit = |u: &str| match u {
        "B" => Some(1.0),
        "KiB" => Some(1024.0),
        "MiB" => Some(1024.0 * 1024.0),
        "GiB" => Some(1024.0 * 1024.0 * 1024.0),
        "TiB" => Some(1024.0f64.powi(4)),
        _ => None,
    };
    let at = (0..t.len().saturating_sub(1)).find(|&i| t[i].parse::<f64>().is_ok() && unit(t[i + 1]).is_some())?;
    let name = t[..at].join(" ");
    if name.is_empty() {
        return None;
    }
    let done = (t[at].parse::<f64>().ok()? * unit(t[at + 1])?) as u64;
    let mut rate = 0;
    let mut eta = None;
    for w in t[at + 2..].windows(2) {
        if let (Ok(n), Some(u)) = (w[0].parse::<f64>(), w[1].strip_suffix("/s").and_then(unit)) {
            rate = (n * u) as u64;
        }
    }
    if t.len() > at + 2 {
        eta = t.last().and_then(|l| seconds(l));
    }
    let of = name.strip_prefix("Total").and_then(|r| {
        let (k, n) = r.trim().strip_prefix('(')?.strip_suffix(')')?.split_once('/')?;
        Some((k.trim().parse().ok()?, n.trim().parse().ok()?))
    });
    Some(Bar { name, done, pct: pct.min(100), rate, eta, of, total: None })
}

/// One state of curl's progress meter, which makepkg shows while it downloads a source file `name`:
/// ` 45 12.3M   45 5.6M    0     0  2.1M      0  0:00:05  0:00:02  0:00:03 2.1M`.
/// The columns are percent, total, percent and bytes received, the same for sent, the average speeds,
/// the times and the current speed. Newer curl leaves unknown times blank.
pub fn parse_curl(line: &str, name: &str) -> Option<Bar> {
    let t: Vec<&str> = line.split_whitespace().collect();
    if t.len() < 9 {
        return None;
    }
    let pct = |s: &str| s.parse::<u8>().ok().filter(|p| *p <= 100);
    let size = |s: &str| {
        let (n, unit) = match s.as_bytes().last()? {
            b'k' => (&s[..s.len() - 1], 1u64 << 10),
            b'M' => (&s[..s.len() - 1], 1 << 20),
            b'G' => (&s[..s.len() - 1], 1 << 30),
            b'T' => (&s[..s.len() - 1], 1 << 40),
            _ => (s, 1),
        };
        Some((n.parse::<f64>().ok()? * unit as f64) as u64)
    };
    pct(t[0])?;
    let total = size(t[1])?;
    let got_pct = pct(t[2])?;
    let got = size(t[3])?;
    pct(t[4])?;
    size(t[5])?;
    let avg = size(t[6])?;
    size(t[7])?;
    let times: Vec<&str> = t[8..].iter().copied().filter(|w| w.contains(':')).collect();
    let eta = times.get(2).and_then(|w| seconds(w));
    let now = t.last().filter(|w| !w.contains(':')).and_then(|w| size(w)).unwrap_or(0);
    Some(Bar { name: name.to_string(), done: got, pct: got_pct, rate: if now > 0 { now } else { avg }, eta, of: None, total: (total > 0).then_some(total) })
}

/// `00:05` or `1:02:03` in seconds. `--:--` and other text give `None`.
fn seconds(s: &str) -> Option<u32> {
    if !s.contains(':') {
        return None;
    }
    s.split(':').try_fold(0u32, |a, x| Some(a * 60 + x.parse::<u32>().ok()?))
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub stage: Stage,
    pub items: Vec<Item>,
    /// What runs now, in words: `linux`, `Arming ConditionNeedsUpdate`.
    pub now: String,
    pub bar: Option<Bar>,
    pub complete: bool,
    since: Instant,
    hook: (usize, usize),
    verb: &'static str,
    /// apt prints its package list over several lines after a heading.
    apt_list: bool,
    /// pacman in a terminal wraps its `Packages (n)` list over several lines.
    pkg_list: bool,
    making: Option<String>,
    need: Option<u64>,
    /// apt's `Need to get` bytes, and the bytes of the files it fetched before the current one.
    apt_need: u64,
    apt_got: u64,
}

impl Progress {
    pub fn new(items: Vec<Item>) -> Progress {
        let mut p = Progress {
            stage: Stage::Prepare,
            items,
            now: String::new(),
            bar: None,
            complete: false,
            since: Instant::now(),
            hook: (0, 0),
            verb: "Installing",
            apt_list: false,
            pkg_list: false,
            making: None,
            need: None,
            apt_need: 0,
            apt_got: 0,
        };
        p.sort();
        p
    }

    fn sort(&mut self) {
        self.items.sort_by(|a, b| (b.aur, &a.name).cmp(&(a.aur, &b.name)));
    }

    pub fn done(&self) -> usize {
        self.items.iter().filter(|i| i.state == State::Done).count()
    }

    pub fn fraction(&self) -> f32 {
        if self.complete {
            return 1.0;
        }
        if self.stage == Stage::Prepare {
            return PREPARE * creep(self.since, 6.0);
        }
        let total = self.bar.as_ref().filter(|b| b.of.is_some()).map(|b| FETCHED * b.pct as f32 / 100.0);
        let sum: f32 = self
            .items
            .iter()
            .map(|i| match total {
                Some(t) if !i.aur && i.state != State::Done => t,
                _ => i.fraction(),
            })
            .sum();
        let hooks = match self.hook {
            (k, n) if n > 0 && self.done() == self.items.len() => ((k.saturating_sub(1)) as f32 + creep(self.since, 10.0)) / n as f32,
            _ => 0.0,
        };
        PREPARE + (1.0 - PREPARE - HOOKS) * sum / self.items.len().max(1) as f32 + HOOKS * hooks
    }

    pub fn status(&self) -> String {
        let many = self.items.len() > 1;
        let named = |verb: &str| match (self.now.as_str(), many) {
            ("", _) | (_, false) => verb.to_string(),
            (now, true) => format!("{verb} {now}"),
        };
        match self.stage {
            Stage::Prepare if self.now.is_empty() => "Getting ready".into(),
            Stage::Prepare => self.now.clone(),
            Stage::Download => {
                let total = self.bar.as_ref().is_some_and(|b| b.of.is_some());
                let mut parts = vec![if total { "Downloading".to_string() } else { named("Downloading") }];
                if let Some(b) = self.bar.as_ref().filter(|b| b.done > 0) {
                    parts.push(match b.size() {
                        Some(s) => format!("{} of {}", crate::format::size(b.done), crate::format::size(s)),
                        None => crate::format::size(b.done),
                    });
                    if b.rate > 0 && b.pct < 100 {
                        parts.push(format!("{}/s", crate::format::size(b.rate)));
                    }
                }
                parts.join(" · ")
            }
            Stage::Verify => "Checking the packages".into(),
            Stage::Build => named("Building"),
            Stage::Install if many && !self.now.is_empty() => {
                format!("{} {} of {} · {}", self.verb, (self.done() + 1).min(self.items.len()), self.items.len(), self.now)
            }
            Stage::Install => self.verb.into(),
            Stage::Finish if self.now.is_empty() => "Finishing up".into(),
            Stage::Finish => format!("Finishing up · {}", self.now),
        }
    }

    fn go(&mut self, s: Stage) {
        if s != self.stage {
            self.stage = s;
            self.since = Instant::now();
            self.now.clear();
            self.bar = None;
        }
        if matches!(s, Stage::Verify | Stage::Install) {
            for i in self.items.iter_mut().filter(|i| !i.aur && matches!(i.state, State::Waiting | State::Fetching)) {
                i.set(State::Fetched);
            }
        }
    }

    pub fn finish(&mut self) {
        self.items.iter_mut().for_each(|i| i.set(State::Done));
        self.complete = true;
    }

    fn item(&mut self, name: &str) -> &mut Item {
        if !self.items.iter().any(|i| i.name == name) {
            self.items.push(Item::new(name, name, false));
            self.sort();
        }
        let at = self.items.iter().position(|i| i.name == name).unwrap_or(0);
        &mut self.items[at]
    }

    fn set_base(&mut self, base: &str, state: State, from: &[State]) {
        if !self.items.iter().any(|i| i.aur && i.base == base) {
            self.items.push(Item::new(base, base, true));
            self.sort();
        }
        for i in self.items.iter_mut().filter(|i| i.aur && i.base == base && from.contains(&i.state)) {
            i.set(state);
        }
    }

    fn install(&mut self, name: &str) {
        self.go(Stage::Install);
        self.settle();
        self.item(name).set(State::Installing);
        self.now = name.to_string();
    }

    fn settle(&mut self) {
        for i in self.items.iter_mut().filter(|i| i.state == State::Installing) {
            i.set(State::Done);
        }
    }

    /// One state of a download bar: a pacman file, or a source file of the AUR package that fetches now.
    pub fn bar(&mut self, b: Bar) {
        // The package databases come before the package list. They are no package.
        if self.stage == Stage::Prepare {
            return;
        }
        if b.of.is_none() {
            let got = b.pct as f32 / 100.0;
            if let Some(base) = &self.making {
                for i in self.items.iter_mut().filter(|i| i.base == *base && i.state == State::Fetching) {
                    i.got = i.got.max(got);
                }
            } else if self.stage == Stage::Download {
                let name = strip_version(b.name.trim_end_matches("-x86_64").trim_end_matches("-any"));
                if let Some(i) = self.items.iter_mut().find(|i| i.name == name && matches!(i.state, State::Waiting | State::Fetching)) {
                    i.set(if b.pct < 100 { State::Fetching } else { State::Fetched });
                    i.got = got;
                }
                if b.pct < 100 {
                    self.now = name.to_string();
                }
            }
        }
        if self.stage == Stage::Download && (b.of.is_some() || self.bar.as_ref().is_none_or(|x| x.of.is_none())) {
            let total = b.total.or(self.need.filter(|_| b.of.is_some()));
            self.bar = Some(Bar { total, ..b });
        }
    }

    pub fn feed(&mut self, line: &str) {
        let l = line.trim();
        if self.pkg_list {
            if line.starts_with(' ') && !l.is_empty() {
                self.list(l);
                return;
            }
            self.pkg_list = false;
        }
        if self.apt_list {
            if line.starts_with("  ") {
                for n in l.split_whitespace() {
                    self.item(n);
                }
                return;
            }
            self.apt_list = false;
        }
        // pacman
        if self.stage == Stage::Prepare {
            let now = [
                (":: Synchronizing package databases", "Updating the package lists"),
                (":: Searching AUR", "Asking the AUR"),
                ("resolving dependencies", "Working out the dependencies"),
            ];
            if let Some((_, now)) = now.iter().find(|(start, _)| l.starts_with(start)) {
                self.now = now.to_string();
                return;
            }
            if l.contains("Downloaded PKGBUILD: ") || l.contains("PKGBUILD up to date") {
                self.now = "Getting the PKGBUILDs".into();
                return;
            }
        }
        if let Some(rest) = l.strip_prefix("Packages (") {
            if let Some((_, names)) = rest.split_once(')') {
                self.list(names);
            }
            self.pkg_list = true;
            return;
        }
        if let Some(size) = l.strip_prefix("Total Download Size:") {
            self.need = Some(crate::format::parse_size(size));
            return;
        }
        if l.starts_with(":: Retrieving packages") {
            self.making = None;
            self.go(Stage::Download);
            return;
        }
        if self.stage == Stage::Download && self.making.is_none() && let Some(file) = l.strip_suffix(" downloading...") {
            self.now = strip_version(file.trim_end_matches("-x86_64").trim_end_matches("-any")).to_string();
            return;
        }
        if let Some((k, n, rest)) = counted(l) {
            let verify = ["checking keys", "checking package integrity", "loading package files", "checking for file conflicts", "checking available"];
            if verify.iter().any(|v| rest.starts_with(v)) {
                self.go(Stage::Verify);
                return;
            }
            for verb in ["upgrading ", "installing ", "reinstalling ", "downgrading "] {
                if let Some(name) = rest.strip_prefix(verb) {
                    self.verb = "Installing";
                    self.install(name.trim_end_matches("..."));
                    return;
                }
            }
            if let Some(name) = rest.strip_prefix("removing ") {
                let name = name.trim_end_matches("...");
                if self.items.iter().any(|i| i.name == name) {
                    self.verb = "Removing";
                    self.install(name);
                }
                return;
            }
            if self.stage == Stage::Finish {
                self.hook = (k, n);
                self.since = Instant::now();
                self.now = rest.trim_end_matches("...").to_string();
            }
            return;
        }
        if l.starts_with(":: Processing package changes") || l.starts_with(":: Running pre-transaction hooks") {
            self.go(Stage::Verify);
            return;
        }
        if l.starts_with(":: Running post-transaction hooks") {
            self.settle();
            self.go(Stage::Finish);
            self.hook = (0, 0);
            return;
        }
        if let Some(rest) = l.strip_prefix("==> Making package: ") {
            self.making = Some(rest.split_whitespace().next().unwrap_or(rest).to_string());
            return;
        }
        if let Some(base) = self.making.clone() {
            if l.starts_with("==> Retrieving sources") {
                self.set_base(&base, State::Fetching, &[State::Waiting]);
                if self.items.iter().any(|i| i.base == base && i.state == State::Fetching) {
                    self.go(Stage::Download);
                    self.bar = None;
                    self.now = base;
                }
                return;
            }
            if l.starts_with("==> Validating source") {
                self.set_base(&base, State::Fetched, &[State::Fetching]);
                return;
            }
            if ["==> Extracting sources", "==> Starting ", "==> Entering fakeroot"].iter().any(|s| l.starts_with(s)) {
                self.set_base(&base, State::Building, &[State::Waiting, State::Fetching, State::Fetched]);
                self.go(Stage::Build);
                self.now = base;
                return;
            }
            if l.starts_with("==> Finished making: ") {
                self.set_base(&base, State::Built, &[State::Waiting, State::Fetching, State::Fetched, State::Building]);
                self.making = None;
                return;
            }
        }
        // apt
        if l.starts_with("The following packages will be upgraded:") || l.starts_with("The following NEW packages will be installed:")
            || l.starts_with("The following packages will be REMOVED:")
        {
            self.apt_list = true;
            return;
        }
        if let Some(rest) = l.strip_prefix("Need to get ") {
            // `Need to get 12.3 MB of archives.`, or `1,234 kB/12.3 MB` when some files are there already.
            let need = rest.split(" of ").next().unwrap_or_default();
            self.apt_need = apt_size(need.rsplit('/').next().unwrap_or(need)).unwrap_or(0);
            return;
        }
        if l.starts_with("Get:") && l.contains(" [") && self.apt_need > 0 {
            self.go(Stage::Download);
            self.now = l.split_whitespace().nth(4).unwrap_or_default().to_string();
            // apt shows no bars without a terminal. Each file it starts adds the one before to the total.
            let size = l.rsplit_once(" [").and_then(|(_, r)| apt_size(r.trim_end_matches(']')));
            if let Some(size) = size {
                let k = l[4..].split_whitespace().next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
                let pct = (self.apt_got * 100 / self.apt_need).min(100) as u8;
                let n = self.items.len().max(k);
                self.bar = Some(Bar { name: "Total".into(), done: self.apt_got, pct, rate: 0, eta: None, of: Some((k - 1, n)), total: Some(self.apt_need) });
                self.apt_got += size;
            }
            return;
        }
        if l.starts_with("Fetched ") && self.apt_need > 0 {
            let n = self.items.len();
            self.bar = Some(Bar { name: "Total".into(), done: self.apt_need, pct: 100, rate: 0, eta: None, of: Some((n, n)), total: Some(self.apt_need) });
            return;
        }
        if let Some(rest) = l.strip_prefix("Unpacking ") {
            self.verb = "Installing";
            return self.install(rest.split([' ', ':']).next().unwrap_or(rest));
        }
        if let Some(rest) = l.strip_prefix("Removing ") {
            self.verb = "Removing";
            return self.install(rest.split([' ', ':']).next().unwrap_or(rest));
        }
        if let Some(rest) = l.strip_prefix("Setting up ") {
            let name = rest.split([' ', ':']).next().unwrap_or(rest);
            self.item(name).set(State::Done);
            return;
        }
        if let Some(rest) = l.strip_prefix("Processing triggers for ") {
            self.settle();
            self.go(Stage::Finish);
            self.now = rest.trim_end_matches("...").to_string();
            return;
        }
        // Homebrew
        if l.starts_with("==> Fetching") || l.starts_with("==> Downloading") {
            self.go(Stage::Download);
            return;
        }
        if let Some(rest) = l.strip_prefix("==> Uninstalling ") {
            self.verb = "Removing";
            return self.install(rest.split_whitespace().next().unwrap_or(rest));
        }
        if let Some(rest) = l.strip_prefix("==> Upgrading ").or_else(|| l.strip_prefix("==> Installing ")) {
            if rest.contains(" outdated package") || rest.starts_with("dependencies") {
                return;
            }
            self.install(rest.split_whitespace().next().unwrap_or(rest));
        }
    }

    fn list(&mut self, names: &str) {
        let mut it = names.split_whitespace().peekable();
        while let Some(v) = it.next() {
            if it.next_if_eq(&"[removal]").is_none() {
                self.item(strip_version(v));
            }
        }
    }
}

pub fn before_meter(line: &str) -> Option<&str> {
    let (head, pct) = line.trim_end().strip_suffix('%')?.rsplit_once(']')?;
    pct.trim().parse::<u8>().ok()?;
    Some(head[..head.rfind('[')?].trim_end())
}

/// apt's sizes: `315 kB`, `12.3 MB`, `1,234 kB`. apt counts in thousands.
fn apt_size(s: &str) -> Option<u64> {
    let (n, unit) = s.trim().split_once(' ')?;
    let mult = match unit.trim() {
        "B" => 1.0,
        "kB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        _ => return None,
    };
    Some((n.replace(',', "").parse::<f64>().ok()? * mult) as u64)
}

/// `(3/12) checking keys in keyring` gives `(3, 12, "checking keys in keyring")`.
fn counted(l: &str) -> Option<(usize, usize, &str)> {
    let rest = l.strip_prefix('(')?;
    let (nums, text) = rest.split_once(')')?;
    let (k, n) = nums.split_once('/')?;
    Some((k.trim().parse().ok()?, n.trim().parse().ok()?, text.trim()))
}

/// pacman lists `name-version-release`. The version starts after the second to last dash.
fn strip_version(v: &str) -> &str {
    let mut it = v.rmatch_indices('-');
    it.next();
    match it.next() {
        Some((i, _)) => &v[..i],
        None => v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(repo: &[&str], aur: &[&str]) -> Progress {
        Progress::new(repo.iter().map(|n| Item::new(n, n, false)).chain(aur.iter().map(|n| Item::new(n, n, true))).collect())
    }

    fn state(p: &Progress, name: &str) -> State {
        p.items.iter().find(|i| i.name == name).unwrap().state
    }

    fn feed(p: &mut Progress, line: &str) {
        let before = p.fraction();
        p.feed(line);
        assert!(p.fraction() >= before, "{line}");
    }

    #[test]
    fn follows_pacman() {
        let mut p = job(&["linux", "python-yaml"], &[]);
        for l in [":: Synchronizing package databases...", "resolving dependencies...", "Packages (4) lib32-glibc-2.42-1  linux-7.3.6.arch1-1  old-1.0-1 [removal]", "              python-yaml-6.0.2-3", "", "Total Download Size:   180.00 MiB", ":: Retrieving packages..."] {
            feed(&mut p, l);
        }
        let names: Vec<&str> = p.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["lib32-glibc", "linux", "python-yaml"]);
        p.bar(parse_bar(" linux-7.3.6.arch1-1-x86_64  82.1 MiB  12.3 MiB/s 00:05 [####--]  56%").unwrap());
        p.bar(parse_bar(" Total ( 1/3)  90.0 MiB  12.3 MiB/s 00:20 [##----]  50%").unwrap());
        assert_eq!((p.stage, state(&p, "linux")), (Stage::Download, State::Fetching));
        assert_eq!(p.status(), "Downloading · 90.0 MiB of 180 MiB · 12.3 MiB/s");
        assert!((p.fraction() - (PREPARE + (1.0 - PREPARE - HOOKS) * FETCHED * 0.5)).abs() < 0.001);
        p.bar(parse_bar(" Total ( 3/3)  180.0 MiB  12.3 MiB/s 00:00 [######]  100%").unwrap());
        feed(&mut p, "(2/3) checking package integrity");
        assert_eq!((p.stage, state(&p, "python-yaml")), (Stage::Verify, State::Fetched));
        feed(&mut p, ":: Processing package changes...");
        feed(&mut p, "(1/3) upgrading lib32-glibc");
        feed(&mut p, "(2/3) upgrading linux");
        feed(&mut p, "(3/4) removing old");
        assert_eq!((p.items.len(), p.done(), state(&p, "linux")), (3, 1, State::Installing));
        feed(&mut p, "(3/3) upgrading python-yaml");
        feed(&mut p, ":: Running post-transaction hooks...");
        feed(&mut p, "(1/9) Arming ConditionNeedsUpdate...");
        assert_eq!((p.done(), p.status().as_str()), (3, "Finishing up · Arming ConditionNeedsUpdate"));
        p.finish();
        assert_eq!(p.fraction(), 1.0);
    }

    #[test]
    fn follows_yay_with_aur_packages_only() {
        let mut p = job(&[], &["soroi-nib-bin", "soroi-docs-bin"]);
        let curl = |pct: u8| parse_curl(&format!("{pct}  8.02M  {pct}  5.75M   0   0  5.69M   0   00:01   00:01   5.69M"), "nib.tar.gz").unwrap();
        feed(&mut p, ":: (1/2) Downloaded PKGBUILD: soroi-nib-bin");
        for name in ["soroi-nib-bin", "soroi-docs-bin"] {
            feed(&mut p, &format!("==> Making package: {name} 0.2.7-1 (Thu Dec 31 00:51:35 2026)"));
            feed(&mut p, "==> Retrieving sources...");
            assert_eq!((p.stage, state(&p, name)), (Stage::Download, State::Fetching));
            let before = p.fraction();
            p.bar(curl(71));
            assert!(p.fraction() > before + 0.1);
            feed(&mut p, "==> Validating source_x86_64 files with sha256sums...");
            assert_eq!(state(&p, name), State::Fetched);
        }
        for name in ["soroi-nib-bin", "soroi-docs-bin"] {
            feed(&mut p, &format!("==> Making package: {name} 0.2.7-1 (Thu Dec 31 00:51:37 2026)"));
            feed(&mut p, "==> Retrieving sources...");
            assert_eq!(state(&p, name), State::Fetched);
            feed(&mut p, "==> Extracting sources...");
            assert_eq!((p.stage, state(&p, name)), (Stage::Build, State::Building));
            feed(&mut p, &format!("==> Finished making: {name} 0.2.7-1 (Thu Dec 31 00:51:39 2026)"));
        }
        feed(&mut p, "Packages (2) soroi-docs-bin-0.9.0-1  soroi-nib-bin-0.2.7-1");
        feed(&mut p, "");
        feed(&mut p, "(2/2) checking keys in keyring");
        assert_eq!(state(&p, "soroi-docs-bin"), State::Built);
        feed(&mut p, "(1/2) upgrading soroi-docs-bin");
        feed(&mut p, "(2/2) upgrading soroi-nib-bin");
        assert_eq!((p.items.len(), p.done(), p.status().as_str()), (2, 1, "Installing 2 of 2 · soroi-nib-bin"));
    }

    #[test]
    fn mixed_job_goes_on_after_repo_hooks() {
        let mut p = Progress::new(vec![Item::new("linux", "linux", false), Item::new("sqlit-cli", "sqlit", true)]);
        for l in ["(1/1) upgrading linux", ":: Running post-transaction hooks...", "(2/2) Updating linux initcpios..."] {
            feed(&mut p, l);
        }
        assert!(p.fraction() < 0.6);
        feed(&mut p, "==> Making package: sqlit 1.4-1 (Sat Dec  5 12:00:00 2026)");
        feed(&mut p, "==> Starting build()...");
        assert_eq!((p.items.len(), p.stage, state(&p, "sqlit-cli")), (2, Stage::Build, State::Building));
    }

    #[test]
    fn follows_apt() {
        let mut p = job(&[], &[]);
        for l in [
            "Get:1 http://deb.debian.org/debian bookworm InRelease [151 kB]",
            "The following packages will be upgraded:",
            "  curl libcurl4",
            "2 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.",
            "Need to get 1,000 kB of archives.",
            "Get:1 http://deb.debian.org/debian bookworm/main amd64 curl amd64 7.88.1-10 [315 kB]",
            "Get:2 http://deb.debian.org/debian bookworm/main amd64 libcurl4 amd64 7.88.1-10 [685 kB]",
        ] {
            feed(&mut p, l);
        }
        let b = p.bar.clone().unwrap();
        assert_eq!((b.done, b.pct, b.of), (315_000, 31, Some((1, 2))));
        for l in ["Fetched 1,000 kB in 1s (900 kB/s)", "Unpacking curl (7.88.1-10) over (7.88.1-9) ...", "Setting up curl (7.88.1-10) ..."] {
            feed(&mut p, l);
        }
        assert_eq!((p.items.len(), p.done(), p.stage), (2, 1, Stage::Install));
    }

    #[test]
    fn cuts_meters() {
        assert_eq!(before_meter("(11/11) installing mariadb-libs      [######]  45%"), Some("(11/11) installing mariadb-libs"));
        assert_eq!(before_meter("(1/9) Arming ConditionNeedsUpdate..."), None);
        assert_eq!(before_meter("[ 45%] Building CXX object"), None);
    }

    #[test]
    fn reads_download_bars() {
        let b = parse_bar(" linux-7.3.6.arch1-1-x86_64           82.1 MiB  12.3 MiB/s 00:05 [###########-----------]  56%").unwrap();
        assert_eq!(b.name, "linux-7.3.6.arch1-1-x86_64");
        assert_eq!(b.done, (82.1 * 1024.0 * 1024.0) as u64);
        assert_eq!((b.pct, b.rate, b.eta, b.of), (56, (12.3 * 1024.0 * 1024.0) as u64, Some(5), None));
        let t = parse_bar(" Total ( 3/12)                       210.4 MiB  20.1 MiB/s 01:02:03 [###---]  31%").unwrap();
        assert_eq!((t.of, t.eta), (Some((3, 12)), Some(3723)));
        let db = parse_bar(" core                                 117.4 KiB   412 KiB/s 00:00 [######################] 100%").unwrap();
        assert_eq!((db.name.as_str(), db.pct), ("core", 100));
        let slow = parse_bar(" glibc-2.42-1-x86_64   0.0   B  0.00   B/s --:-- [----------------------]   0%").unwrap();
        assert_eq!((slow.done, slow.eta, slow.pct), (0, None, 0));
        assert!(parse_bar("(3/12) checking package integrity").is_none());
        assert!(parse_bar("Total Download Size:   450.00 MiB").is_none());
        assert!(parse_bar("100%").is_none());
    }

    #[test]
    fn reads_curl_meters() {
        let old = parse_curl(" 45 12.3M   45 5.6M    0     0  2.1M      0  0:00:05  0:00:02  0:00:03 2.2M", "x.tar.gz").unwrap();
        assert_eq!((old.pct, old.eta, old.rate), (45, Some(3), (2.2 * 1024.0 * 1024.0) as u64));
        let new = parse_curl(" 41  6.03M  41  2.49M   0      0  2.40M      0   00:02   00:01   00:01   2.45M", "x.tar.gz").unwrap();
        assert_eq!((new.pct, new.done, new.eta), (41, (2.49 * 1024.0 * 1024.0) as u64, Some(1)));
        let unknown = parse_curl("100  812k   0      0   0      0   0      0 --:--:-- --:--:-- --:--:--     0", "x").unwrap();
        assert_eq!((unknown.done, unknown.eta), (0, None));
        assert!(parse_curl("  % Total    % Received % Xferd  Average Speed  Time    Time    Time   Current", "x").is_none());
        assert!(parse_curl("Dload  Upload  Total   Spent   Left   Speed", "x").is_none());
    }

    #[test]
    fn strips_versions() {
        assert_eq!(strip_version("linux-7.3.6.arch1-1"), "linux");
        assert_eq!(strip_version("lib32-glibc-2.42-1"), "lib32-glibc");
        assert_eq!(strip_version("odd"), "odd");
    }
}
