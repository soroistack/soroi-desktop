//! Reads pacman, yay, makepkg, apt and Homebrew output and keeps the job's stage and each package's state
//! for the progress view.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Prepare,
    Download,
    Build,
    Verify,
    Install,
    Finish,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Prepare => "Prepare",
            Stage::Download => "Download",
            Stage::Build => "Build",
            Stage::Verify => "Check",
            Stage::Install => "Install",
            Stage::Finish => "Finish",
        }
    }

    /// How much of the whole bar the stage takes. Downloads, builds and installs are most of a job's time.
    pub fn weight(self) -> f32 {
        match self {
            Stage::Download | Stage::Build | Stage::Install => 2.0,
            Stage::Prepare | Stage::Verify | Stage::Finish => 1.0,
        }
    }

    pub fn doing(self) -> &'static str {
        match self {
            Stage::Prepare => "Preparing",
            Stage::Download => "Downloading",
            Stage::Build => "Building",
            Stage::Verify => "Checking packages",
            Stage::Install => "Installing",
            Stage::Finish => "Finishing",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    /// Downloading, building or installing now.
    Active,
    /// The file is here and waits for its install.
    Fetched,
    /// An AUR package that is built and waits for its install.
    Built,
    Done,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub state: State,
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
}

impl Bar {
    /// All bytes of the file or the job, from the part done and the percent.
    pub fn size(&self) -> Option<u64> {
        (self.pct > 0).then(|| self.done * 100 / self.pct as u64)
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
    Some(Bar { name, done, pct: pct.min(100), rate, eta, of })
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
    size(t[1])?;
    let got_pct = pct(t[2])?;
    let got = size(t[3])?;
    pct(t[4])?;
    size(t[5])?;
    let avg = size(t[6])?;
    size(t[7])?;
    let times: Vec<&str> = t[8..].iter().copied().filter(|w| w.contains(':')).collect();
    let eta = times.get(2).and_then(|w| seconds(w));
    let now = t.last().filter(|w| !w.contains(':')).and_then(|w| size(w)).unwrap_or(0);
    Some(Bar { name: name.to_string(), done: got, pct: got_pct, rate: if now > 0 { now } else { avg }, eta, of: None })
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
    /// The stages this job goes through, in order. Build joins when an AUR package builds.
    pub stages: Vec<Stage>,
    pub items: Vec<Item>,
    /// The items that were built or installed, in the order they started.
    pub started: Vec<usize>,
    /// `(k, n)` of the stage's last counted line, like pacman's `(3/12)`.
    pub step: Option<(usize, usize)>,
    /// What runs now, in words: `linux`, `Arming ConditionNeedsUpdate`.
    pub now: String,
    /// apt prints its package list over several lines after a heading.
    apt_list: bool,
    /// The job ended well and every stage shows as done.
    pub complete: bool,
    /// Download bars of the files, newest state each, in the order they started.
    pub downloads: Vec<Bar>,
    /// The Total bar over all files of this download.
    pub total: Option<Bar>,
    /// pacman in a terminal wraps its `Packages (n)` list over several lines.
    pkg_list: bool,
    /// The package of makepkg's last `Making package` line, until its next step tells a build from a download.
    making: Option<String>,
    /// The AUR package whose source files download now.
    fetching: Option<String>,
    /// apt's `Need to get` bytes, and the bytes of the files it fetched before the current one.
    apt_need: u64,
    apt_got: u64,
    /// The packages that were done when the builds started, and the builds finished since.
    before_builds: usize,
    built: usize,
}

/// What a job builds, which sets the order of its stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Repo packages only.
    Repo,
    /// yay and paru install the repo packages first, then build the AUR ones.
    Mixed,
    /// One AUR package: it builds first, then pacman installs it.
    Aur,
}

impl Progress {
    pub fn new(plan: Plan) -> Progress {
        use Stage::*;
        let stages = match plan {
            Plan::Repo => vec![Prepare, Download, Verify, Install, Finish],
            Plan::Mixed => vec![Prepare, Download, Verify, Install, Build, Finish],
            Plan::Aur => vec![Prepare, Build, Verify, Install, Finish],
        };
        Progress { stage: Prepare, stages, items: Vec::new(), started: Vec::new(), step: None, now: String::new(), apt_list: false, complete: false, downloads: Vec::new(), total: None, pkg_list: false, making: None, fetching: None, apt_need: 0, apt_got: 0, before_builds: 0, built: 0 }
    }

    fn index(&self, s: Stage) -> usize {
        self.stages.iter().position(|x| *x == s).unwrap_or(0)
    }

    /// A Mixed job has a pacman run before the builds. Its hooks do not finish the job.
    fn builds_later(&self) -> bool {
        self.stages.contains(&Stage::Build) && self.index(self.stage) < self.index(Stage::Build)
            && self.index(Stage::Install) < self.index(Stage::Build)
    }

    pub fn done(&self) -> usize {
        self.items.iter().filter(|i| i.state == State::Done).count()
    }

    /// 0 to 1 for the whole job: the stages before this one, and this one's own count.
    pub fn fraction(&self) -> f32 {
        if self.complete {
            return 1.0;
        }
        let sum = |s: &[Stage]| s.iter().map(|s| s.weight()).sum::<f32>();
        let before = sum(&self.stages[..self.index(self.stage)]);
        (before + self.stage.weight() * self.inside().clamp(0.0, 1.0)) / sum(&self.stages)
    }

    /// 0 to 1 for the current stage.
    fn inside(&self) -> f32 {
        if self.stage == Stage::Download
            && let Some(b) = self.total.as_ref().or(self.downloads.last().filter(|_| self.downloads.len() == 1))
        {
            return b.pct as f32 / 100.0;
        }
        match (self.stage, self.step) {
            (Stage::Install, _) if !self.items.is_empty() => self.done() as f32 / self.items.len() as f32,
            (Stage::Build, _) => self.built as f32 / self.items.len().saturating_sub(self.before_builds).max(1) as f32,
            (_, Some((k, n))) if n > 0 => (k.saturating_sub(1)) as f32 / n as f32,
            _ => 0.0,
        }
    }

    /// Moves to stage `s`. The stages never go back: a later pacman run, like the install after a build,
    /// counts as part of the stage the job is in. Returns false then.
    fn go(&mut self, s: Stage) -> bool {
        if !self.stages.contains(&s) {
            // A build nobody expected, like an AUR dependency.
            let at = self.index(Stage::Finish);
            self.stages.insert(at, s);
        }
        if self.index(s) < self.index(self.stage) {
            return false;
        }
        if s != self.stage {
            self.step = None;
            // The finished file rows stay during the short check, then the installs take their place.
            if s != Stage::Verify {
                self.end_downloads();
            }
            if s == Stage::Build {
                self.before_builds = self.done();
            }
        }
        self.stage = s;
        true
    }

    /// After a good exit: every package is done and the view moves one stage on. The output often skips
    /// the last stages, so they show one by one before the view closes. Returns false when nothing is left.
    pub fn finish_step(&mut self) -> bool {
        if self.complete {
            return false;
        }
        for i in &mut self.items {
            i.state = State::Done;
        }
        self.now.clear();
        self.step = None;
        match self.stages.get(self.index(self.stage) + 1) {
            Some(&next) => self.stage = next,
            None => self.complete = true,
        }
        true
    }

    fn item(&mut self, name: &str) -> &mut Item {
        let at = match self.items.iter().position(|i| i.name == name) {
            Some(at) => at,
            None => {
                self.items.push(Item { name: name.to_string(), state: State::Waiting });
                self.items.len() - 1
            }
        };
        &mut self.items[at]
    }

    /// One package starts. The one before it is done.
    fn start(&mut self, name: &str, after: State) {
        for i in &mut self.items {
            if i.state == State::Active {
                i.state = after;
            }
        }
        self.item(name).state = State::Active;
        self.now = name.to_string();
        if let Some(at) = self.items.iter().position(|i| i.name == name)
            && !self.started.contains(&at)
        {
            self.started.push(at);
        }
    }

    fn settle(&mut self, to: State) {
        for i in &mut self.items {
            if i.state == State::Active {
                i.state = to;
            }
        }
    }

    /// One state of a download bar: a pacman file, or a source file of the AUR package that fetches now.
    pub fn bar(&mut self, b: Bar) {
        if b.of.is_some() {
            self.total = Some(b);
            return;
        }
        // The package databases come before the package list. They are no package.
        if self.stage == Stage::Prepare {
            return;
        }
        let pkg = match &self.fetching {
            Some(p) => Some(p.clone()),
            None if self.stage == Stage::Download => Some(strip_version(b.name.trim_end_matches("-x86_64").trim_end_matches("-any")).to_string()),
            None => None,
        };
        if let Some(name) = pkg {
            if let Some(i) = self.items.iter_mut().find(|i| i.name == name && i.state != State::Done) {
                i.state = if b.pct < 100 { State::Active } else { State::Fetched };
            }
            if b.pct < 100 {
                self.now = name;
            }
        }
        match self.downloads.iter_mut().find(|d| d.name == b.name) {
            Some(d) => *d = b,
            None => self.downloads.push(b),
        }
    }

    /// The view shows the file rows from the first bar until the downloads end. Finished files stay, so
    /// AUR sources, which download one after another, do not close and open the rows for each file.
    pub fn downloading(&self) -> bool {
        !self.downloads.is_empty()
    }

    fn end_downloads(&mut self) {
        self.downloads.clear();
        self.total = None;
    }

    pub fn feed(&mut self, line: &str) {
        let l = line.trim();
        if self.pkg_list {
            if line.starts_with(' ') && !l.is_empty() {
                for v in l.split_whitespace() {
                    self.item(strip_version(v));
                }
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
        if l.starts_with(":: Synchronizing package databases") || l == "resolving dependencies..." {
            self.go(Stage::Prepare);
            return;
        }
        if let Some(rest) = l.strip_prefix("Packages (") {
            if let Some((_, names)) = rest.split_once(')') {
                for v in names.split_whitespace() {
                    let name = strip_version(v);
                    self.item(name);
                }
            }
            self.pkg_list = true;
            return;
        }
        // yay lists the AUR packages early, one PKGBUILD each.
        if let Some((_, name)) = l.split_once("Downloaded PKGBUILD: ") {
            self.item(name.trim());
            return;
        }
        if l.starts_with(":: Retrieving packages") {
            self.go(Stage::Download);
            self.fetching = None;
            self.total = None;
            return;
        }
        if self.stage == Stage::Download && l.ends_with(" downloading...") {
            self.now = l.trim_end_matches(" downloading...").trim_end_matches("-x86_64").trim_end_matches("-any").to_string();
            return;
        }
        if let Some((k, n, rest)) = counted(l) {
            let verify = ["checking keys", "checking package integrity", "loading package files", "checking for file conflicts", "checking available"];
            if verify.iter().any(|v| rest.starts_with(v)) {
                if self.go(Stage::Verify) {
                    self.step = Some((k, n));
                }
                self.now = rest.to_string();
                return;
            }
            for verb in ["upgrading ", "installing ", "reinstalling ", "downgrading ", "removing "] {
                if let Some(name) = rest.strip_prefix(verb) {
                    if self.go(Stage::Install) {
                        self.step = Some((k, n));
                    }
                    let name = name.trim_end_matches("...");
                    self.start(name, State::Done);
                    return;
                }
            }
            if self.stage == Stage::Finish {
                self.step = Some((k, n));
                self.now = rest.trim_end_matches("...").to_string();
            } else if self.stage == Stage::Install {
                self.step = None;
                self.now = rest.trim_end_matches("...").to_string();
            }
            return;
        }
        if l.starts_with(":: Processing package changes") || l.starts_with(":: Running pre-transaction hooks") {
            self.go(Stage::Install);
            return;
        }
        if l.starts_with(":: Running post-transaction hooks") {
            self.settle(State::Done);
            if self.builds_later() {
                self.now = "Running hooks".into();
            } else {
                self.go(Stage::Finish);
            }
            return;
        }
        // makepkg, through yay, paru or alone. Its next step tells a build from a source download.
        if let Some(rest) = l.strip_prefix("==> Making package: ") {
            let name = rest.split_whitespace().next().unwrap_or(rest);
            self.item(name);
            self.making = Some(name.to_string());
            return;
        }
        if l.starts_with("==> ")
            && let Some(name) = self.making.take()
        {
            if l.starts_with("==> Retrieving sources") {
                // yay and paru download the sources of all AUR packages before they install anything,
                // with `makepkg --verifysource`. That checks no dependencies, so the sources come next.
                self.go(if self.stages.contains(&Stage::Download) { Stage::Download } else { Stage::Build });
                self.now = name.clone();
                self.fetching = Some(name);
                return;
            }
            self.fetching = None;
            self.go(Stage::Build);
            self.end_downloads();
            self.step = None;
            self.start(&name, State::Built);
        }
        if let Some(rest) = l.strip_prefix("==> Finished making: ") {
            let name = rest.split_whitespace().next().unwrap_or(rest);
            self.item(name).state = State::Built;
            self.built += 1;
            return;
        }
        if self.stage == Stage::Build && l.starts_with("==> ") {
            // makepkg alone downloads the sources inside the build.
            if l.starts_with("==> Extracting sources") {
                self.end_downloads();
            }
            self.now = l.trim_start_matches("==> ").trim_end_matches("...").to_string();
            return;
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
        if l.starts_with("Get:") && l.contains(" [") && !self.items.is_empty() {
            self.go(Stage::Download);
            self.now = l.split_whitespace().nth(4).unwrap_or_default().to_string();
            // apt shows no bars without a terminal. Each file it starts adds the one before to the total.
            let size = l.rsplit_once(" [").and_then(|(_, r)| apt_size(r.trim_end_matches(']')));
            if let (Some(size), true) = (size, self.apt_need > 0) {
                let k = l[4..].split_whitespace().next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
                let pct = (self.apt_got * 100 / self.apt_need).min(100) as u8;
                let n = self.items.len().max(k);
                self.total = Some(Bar { name: "Total".into(), done: self.apt_got, pct, rate: 0, eta: None, of: Some((k - 1, n)) });
                self.apt_got += size;
            }
            return;
        }
        if l.starts_with("Fetched ") && self.apt_need > 0 {
            let n = self.items.len();
            self.total = Some(Bar { name: "Total".into(), done: self.apt_need, pct: 100, rate: 0, eta: None, of: Some((n, n)) });
            return;
        }
        if let Some(rest) = l.strip_prefix("Unpacking ").or_else(|| l.strip_prefix("Removing ")) {
            self.go(Stage::Install);
            let name = rest.split([' ', ':']).next().unwrap_or(rest);
            return self.start(name, State::Done);
        }
        if let Some(rest) = l.strip_prefix("Setting up ") {
            let name = rest.split([' ', ':']).next().unwrap_or(rest);
            self.item(name).state = State::Done;
            return;
        }
        if l.starts_with("Processing triggers for ") {
            self.go(Stage::Finish);
            self.now = l.trim_start_matches("Processing triggers for ").trim_end_matches("...").to_string();
            return;
        }
        // Homebrew
        if l.starts_with("==> Fetching") || l.starts_with("==> Downloading") {
            self.go(Stage::Download);
            return;
        }
        if let Some(rest) = l.strip_prefix("==> Upgrading ").or_else(|| l.strip_prefix("==> Installing ")).or_else(|| l.strip_prefix("==> Uninstalling ")) {
            if rest.contains(" outdated package") || rest.starts_with("dependencies") {
                return;
            }
            self.go(Stage::Install);
            let name = rest.split_whitespace().next().unwrap_or(rest);
            self.start(name, State::Done);
        }
    }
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

    #[test]
    fn follows_pacman() {
        let mut p = Progress::new(Plan::Repo);
        for l in [
            ":: Synchronizing package databases...",
            "resolving dependencies...",
            "Packages (3) lib32-glibc-2.42-1  linux-7.3.6.arch1-1  python-yaml-6.0.2-3",
            ":: Retrieving packages...",
            " linux-7.3.6.arch1-1-x86_64 downloading...",
        ] {
            p.feed(l);
        }
        assert_eq!(p.stage, Stage::Download);
        assert_eq!(p.now, "linux-7.3.6.arch1-1");
        let names: Vec<&str> = p.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["lib32-glibc", "linux", "python-yaml"]);
        p.feed("(2/3) checking package integrity");
        assert_eq!((p.stage, p.step), (Stage::Verify, Some((2, 3))));
        p.feed(":: Processing package changes...");
        p.feed("(1/3) upgrading lib32-glibc");
        p.feed("(2/3) upgrading linux");
        assert_eq!(p.done(), 1);
        assert_eq!(p.items[1].state, State::Active);
        p.feed(":: Running post-transaction hooks...");
        p.feed("(1/9) Arming ConditionNeedsUpdate...");
        assert_eq!((p.stage, p.now.as_str()), (Stage::Finish, "Arming ConditionNeedsUpdate"));
        assert_eq!(p.done(), 2);
        assert!(p.fraction() >= 0.8);
    }

    #[test]
    fn adds_build_for_aur() {
        let mut p = Progress::new(Plan::Repo);
        p.feed("==> Making package: sqlit 1.4-1 (Sat Dec  5 12:00:00 2026)");
        p.feed("==> Checking runtime dependencies...");
        p.feed("==> Retrieving sources...");
        assert_eq!(p.stages, [Stage::Prepare, Stage::Download, Stage::Verify, Stage::Install, Stage::Build, Stage::Finish]);
        assert_eq!(p.now, "Retrieving sources");
        p.feed("==> Finished making: sqlit 1.4-1 (Sat Dec  5 12:01:00 2026)");
        assert_eq!(p.items[0].state, State::Built);
        p.feed("(1/1) upgrading sqlit");
        assert_eq!(p.items[0].state, State::Active);
    }

    #[test]
    fn mixed_job_builds_after_repo_hooks() {
        let mut p = Progress::new(Plan::Mixed);
        p.feed("Packages (1) linux-7.3.6.arch1-1");
        p.feed("(1/1) upgrading linux");
        p.feed(":: Running post-transaction hooks...");
        p.feed("(1/2) Updating linux initcpios...");
        assert_eq!((p.stage, p.now.as_str()), (Stage::Install, "Updating linux initcpios"));
        p.feed("==> Making package: sqlit 1.4-1 (Sat Dec  5 12:00:00 2026)");
        p.feed("==> Checking runtime dependencies...");
        let before = p.fraction();
        p.feed("==> Finished making: sqlit 1.4-1 (Sat Dec  5 12:01:00 2026)");
        assert!(p.fraction() > before);
        p.feed("(1/1) checking keys in keyring");
        p.feed("(1/1) upgrading sqlit");
        assert_eq!(p.stage, Stage::Build);
        p.feed(":: Running post-transaction hooks...");
        assert_eq!(p.stage, Stage::Finish);
        assert_eq!(p.done(), 2);
    }

    #[test]
    fn follows_apt() {
        let mut p = Progress::new(Plan::Repo);
        for l in [
            "The following packages will be upgraded:",
            "  curl libcurl4",
            "2 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.",
            "Get:1 http://deb.debian.org/debian bookworm/main amd64 curl amd64 7.88.1-10 [315 kB]",
            "Unpacking curl (7.88.1-10) over (7.88.1-9) ...",
            "Setting up curl (7.88.1-10) ...",
        ] {
            p.feed(l);
        }
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.done(), 1);
        assert_eq!(p.stage, Stage::Install);
    }

    #[test]
    fn apt_fetches_add_up() {
        let mut p = Progress::new(Plan::Repo);
        p.feed("The following packages will be upgraded:");
        p.feed("  curl libcurl4");
        p.feed("Need to get 1,000 kB of archives.");
        p.feed("Get:1 http://deb.debian.org/debian bookworm/main amd64 curl amd64 7.88.1-10 [315 kB]");
        p.feed("Get:2 http://deb.debian.org/debian bookworm/main amd64 libcurl4 amd64 7.88.1-10 [685 kB]");
        let t = p.total.clone().unwrap();
        assert_eq!((t.done, t.pct, t.of), (315_000, 31, Some((1, 2))));
        assert!(p.downloading() || p.stage == Stage::Download);
        p.feed("Fetched 1,000 kB in 1s (900 kB/s)");
        assert_eq!(p.total.as_ref().map(|t| t.pct), Some(100));
    }

    /// yay downloads the sources of every AUR package first, then installs the repo packages, then builds.
    #[test]
    fn yay_source_downloads_are_no_builds() {
        let mut p = Progress::new(Plan::Mixed);
        p.feed(":: Synchronizing package databases...");
        p.bar(parse_bar(" core  117.4 KiB  412 KiB/s 00:00 [####] 100%").unwrap());
        p.feed(":: (1/1) Downloaded PKGBUILD: soroi-headroom-bin");
        p.feed("==> Making package: soroi-headroom-bin 0.5.1-1 (Tue Dec 15 00:29:31 2026)");
        p.feed("==> Retrieving sources...");
        p.feed("  -> Downloading headroom-0.5.1-x86_64.tar.gz...");
        p.bar(parse_curl(" 41  6.03M  41  2.49M   0      0  2.40M      0   00:02   00:01   00:01   2.45M", "headroom-0.5.1-x86_64.tar.gz").unwrap());
        assert_eq!(p.stage, Stage::Download);
        assert_eq!(p.items[0].state, State::Active);
        assert!(p.downloading());
        p.bar(parse_curl("100  6.03M 100  6.03M   0      0  4.89M      0   00:01   00:01              0", "headroom-0.5.1-x86_64.tar.gz").unwrap());
        p.feed("==> Validating source files with sha256sums...");
        assert_eq!(p.items[0].state, State::Fetched);
        p.feed("Packages (1) linux-7.3.6.arch1-1");
        p.feed(":: Retrieving packages...");
        p.bar(parse_bar(" linux-7.3.6.arch1-1-x86_64  82.1 MiB  12.3 MiB/s 00:05 [####--]  56%").unwrap());
        assert_eq!(p.downloads.len(), 2);
        assert_eq!(p.items[1].state, State::Active);
        p.feed("(1/1) upgrading linux");
        p.feed(":: Running post-transaction hooks...");
        assert_eq!(p.items[0].state, State::Fetched);
        p.feed("==> Making package: soroi-headroom-bin 0.5.1-1 (Tue Dec 15 00:30:00 2026)");
        p.feed("==> Checking runtime dependencies...");
        assert_eq!((p.stage, p.items[0].state), (Stage::Build, State::Active));
        assert!(!p.downloading());
    }

    /// Two AUR packages: yay fetches their sources one after another. Both rows stay until the builds start.
    #[test]
    fn aur_downloads_stay_until_the_build() {
        let mut p = Progress::new(Plan::Aur);
        let done = |f: &str| parse_curl("100  6.03M 100  6.03M   0      0  4.89M      0   00:01   00:01              0", f).unwrap();
        for (pkg, file) in [("soroi-dayglass-bin", "dayglass.tar.gz"), ("soroi-dispatch-bin", "dispatch.tar.gz")] {
            p.feed(&format!("==> Making package: {pkg} 0.1.0-1 (Thu Dec 17 23:24:00 2026)"));
            p.feed("==> Retrieving sources...");
            p.bar(done(file));
            assert!(p.downloading());
        }
        assert_eq!(p.downloads.len(), 2);
        p.feed("==> Making package: soroi-dayglass-bin 0.1.0-1 (Thu Dec 17 23:24:10 2026)");
        p.feed("==> Checking runtime dependencies...");
        assert!(!p.downloading());
    }

    #[test]
    fn finish_steps_through_skipped_stages() {
        let mut p = Progress::new(Plan::Repo);
        p.feed(":: Retrieving packages...");
        let left = p.stages.len() - p.stages.iter().position(|s| *s == p.stage).unwrap();
        let mut steps = 0;
        while p.finish_step() {
            steps += 1;
        }
        assert_eq!(steps, left);
        assert!(p.complete);
        assert_eq!(p.fraction(), 1.0);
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
    fn bars_drive_the_download_stage() {
        let mut p = Progress::new(Plan::Repo);
        p.feed("Packages (2) linux-7.3.6.arch1-1  glibc-2.42-1");
        p.feed("              mesa-26.1-1");
        p.feed("");
        assert_eq!(p.items.len(), 3);
        p.bar(parse_bar(" core  117.4 KiB  412 KiB/s 00:00 [####] 100%").unwrap());
        p.feed(":: Retrieving packages...");
        assert!(p.downloads.is_empty());
        p.bar(parse_bar(" linux-7.3.6.arch1-1-x86_64  82.1 MiB  12.3 MiB/s 00:05 [####--]  56%").unwrap());
        p.bar(parse_bar(" Total ( 1/3)  90.0 MiB  12.3 MiB/s 00:20 [##----]  40%").unwrap());
        assert_eq!(p.items[0].state, State::Active);
        assert_eq!(p.now, "linux");
        assert_eq!(p.downloads.iter().filter(|d| d.pct < 100).count(), 1);
        let f = p.fraction();
        assert!(f > 1.0 / 5.0 && f < 2.0 / 5.0, "{f}");
        p.bar(parse_bar(" linux-7.3.6.arch1-1-x86_64  145.0 MiB  12.3 MiB/s 00:00 [######] 100%").unwrap());
        assert_eq!(p.items[0].state, State::Fetched);
        assert_eq!(p.downloads.iter().filter(|d| d.pct < 100).count(), 0);
    }

    #[test]
    fn strips_versions() {
        assert_eq!(strip_version("linux-7.3.6.arch1-1"), "linux");
        assert_eq!(strip_version("lib32-glibc-2.42-1"), "lib32-glibc");
        assert_eq!(strip_version("odd"), "odd");
    }
}
