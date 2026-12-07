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
    /// An AUR package that is built and waits for its install.
    Built,
    Done,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub state: State,
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub stage: Stage,
    /// The stages this job goes through, in order. Build joins when an AUR package builds.
    pub stages: Vec<Stage>,
    pub items: Vec<Item>,
    /// `(k, n)` of the stage's last counted line, like pacman's `(3/12)`.
    pub step: Option<(usize, usize)>,
    /// What runs now, in words: `linux`, `Arming ConditionNeedsUpdate`.
    pub now: String,
    /// apt prints its package list over several lines after a heading.
    apt_list: bool,
    /// The job ended well and every stage shows as done.
    pub complete: bool,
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
        Progress { stage: Prepare, stages, items: Vec::new(), step: None, now: String::new(), apt_list: false, complete: false }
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
        let i = self.stages.iter().position(|s| *s == self.stage).unwrap_or(0);
        let inside = match (self.stage, self.step) {
            (Stage::Install, _) if !self.items.is_empty() => self.done() as f32 / self.items.len() as f32,
            (_, Some((k, n))) if n > 0 => (k.saturating_sub(1)) as f32 / n as f32,
            _ => 0.0,
        };
        (i as f32 + inside.clamp(0.0, 1.0)) / self.stages.len() as f32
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
    }

    fn settle(&mut self, to: State) {
        for i in &mut self.items {
            if i.state == State::Active {
                i.state = to;
            }
        }
    }

    pub fn feed(&mut self, line: &str) {
        let l = line.trim();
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
            return;
        }
        // yay lists the AUR packages early, one PKGBUILD each.
        if let Some((_, name)) = l.split_once("Downloaded PKGBUILD: ") {
            self.item(name.trim());
            return;
        }
        if l.starts_with(":: Retrieving packages") {
            self.go(Stage::Download);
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
        // makepkg, through yay, paru or alone
        if let Some(rest) = l.strip_prefix("==> Making package: ") {
            self.go(Stage::Build);
            self.step = None;
            let name = rest.split_whitespace().next().unwrap_or(rest);
            return self.start(name, State::Built);
        }
        if let Some(rest) = l.strip_prefix("==> Finished making: ") {
            let name = rest.split_whitespace().next().unwrap_or(rest);
            self.item(name).state = State::Built;
            return;
        }
        if self.stage == Stage::Build && l.starts_with("==> ") {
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
        if l.starts_with("Get:") && l.contains(" [") && !self.items.is_empty() {
            self.go(Stage::Download);
            self.now = l.split_whitespace().nth(4).unwrap_or_default().to_string();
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
    fn strips_versions() {
        assert_eq!(strip_version("linux-7.3.6.arch1-1"), "linux");
        assert_eq!(strip_version("lib32-glibc-2.42-1"), "lib32-glibc");
        assert_eq!(strip_version("odd"), "odd");
    }
}
