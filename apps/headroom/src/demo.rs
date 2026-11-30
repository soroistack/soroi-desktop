//! A made-up home folder and disk list, so screenshots never show this machine's files.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::mounts::Mount;
use crate::tree::{Id, Kind, ROOT, Tree};

const G: u64 = 1024 * 1024 * 1024;
const M: u64 = 1024 * 1024;

pub const HOST: &str = "workstation";

pub const HOME: &str = "/home/alex";

pub fn mounts() -> Vec<Mount> {
    let m = |path: &str, device: &str, fstype: &str, total: u64, free: u64| Mount {
        path: PathBuf::from(path),
        device: device.into(),
        fstype: fstype.into(),
        total,
        free,
    };
    vec![
        m("/", "/dev/nvme0n1p2", "btrfs", 930 * G, 214 * G),
        m("/boot", "/dev/nvme0n1p1", "vfat", 1022 * M, 868 * M),
        m("/home", "/dev/nvme0n1p2", "btrfs", 930 * G, 214 * G),
        m("/run/media/alex/Archive", "/dev/sda1", "exfat", 1863 * G, 1702 * G),
    ]
}

/// Small deterministic generator, so every screenshot shows the same tree.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo).max(1)
    }
}

struct Build {
    t: Tree,
    rng: Rng,
    /// Folders by parent and name. The tree has no children lists before `finish`.
    dirs: HashMap<(Id, String), Id>,
}

impl Build {
    fn dir(&mut self, parent: Id, name: &str) -> Id {
        let mtime = 1_764_000_000 - self.rng.range(0, 90 * 86_400) as i64;
        let id = self.t.add(parent, name, Kind::Dir, 4096, mtime);
        self.dirs.insert((parent, name.to_string()), id);
        id
    }

    fn file(&mut self, parent: Id, name: &str, size: u64) {
        let mtime = 1_764_000_000 - self.rng.range(0, 400 * 86_400) as i64;
        self.t.add(parent, name, Kind::File, size, mtime);
    }

    /// `n` files with sizes between `lo` and `hi`, named after `stem`.
    fn spread(&mut self, parent: Id, stem: &str, ext: &str, n: usize, lo: u64, hi: u64) {
        for i in 0..n {
            let size = self.rng.range(lo, hi);
            self.file(parent, &format!("{stem}-{i:03}.{ext}"), size);
        }
    }

    fn path(&mut self, parent: Id, rel: &str) -> Id {
        let mut cur = parent;
        for part in rel.split('/') {
            cur = match self.dirs.get(&(cur, part.to_string())).copied() {
                Some(c) => c,
                None => self.dir(cur, part),
            };
        }
        cur
    }
}

pub fn tree() -> Tree {
    let mut b = Build { t: Tree::new(PathBuf::from(HOME)), rng: Rng(0x9e37_79b9_7f4a_7c15), dirs: HashMap::new() };
    let r = ROOT;

    let steam = b.path(r, ".local/share/Steam/steamapps/common");
    for (game, size) in [("Baldurs Gate 3", 42 * G), ("Cyberpunk 2077", 23 * G), ("Hades II", 9 * G), ("Factorio", 4 * G)] {
        let d = b.dir(steam, game);
        b.spread(d, "data", "pak", 12, size / 18, size / 8);
    }
    let shader = b.path(r, ".local/share/Steam/steamapps/shadercache");
    b.spread(shader, "cache", "bin", 30, 40 * M, 120 * M);

    let cache = b.path(r, ".cache");
    for (name, n, lo, hi) in [("yay", 40, 20 * M, 400 * M), ("mozilla", 60, 2 * M, 30 * M), ("pnpm", 300, M, 20 * M), ("pip", 50, M, 30 * M), ("thumbnails", 400, 10_000, 200_000)] {
        let d = b.dir(cache, name);
        b.spread(d, name, "bin", n, lo, hi);
    }

    let code = b.dir(r, "Code");
    for (proj, deps) in [("shop-frontend", 1400 * M), ("api", 600 * M), ("game-engine", 9 * G), ("dotfiles", 0), ("site", 900 * M), ("notes", 0)] {
        let d = b.dir(code, proj);
        let src = b.dir(d, "src");
        b.spread(src, "mod", "ts", 60, 2_000, 60_000);
        if proj == "game-engine" {
            let t = b.path(d, "target/release/deps");
            b.spread(t, "lib", "rlib", 80, 20 * M, 200 * M);
        } else if deps > 0 {
            let nm = b.dir(d, "node_modules");
            for i in 0..40 {
                let pkg = b.dir(nm, &format!("pkg-{i:02}"));
                b.spread(pkg, "index", "js", 6, deps / 400, deps / 120);
            }
        }
        b.file(d, ".git", 30 * M);
    }

    let videos = b.dir(r, "Videos");
    b.spread(videos, "recording", "mkv", 14, 800 * M, 6 * G);
    let pics = b.path(r, "Pictures/Camera");
    b.spread(pics, "IMG", "jpg", 240, 3 * M, 9 * M);
    let shots = b.path(r, "Pictures/Screenshots");
    b.spread(shots, "shot", "png", 120, 200_000, 2 * M);

    let dl = b.dir(r, "Downloads");
    b.file(dl, "archlinux-2026.11.01-x86_64.iso", 1300 * M);
    b.file(dl, "ubuntu-26.04-desktop-amd64.iso", 6 * G);
    b.spread(dl, "invoice", "pdf", 40, 60_000, 400_000);
    b.file(dl, "dataset.tar.zst", 14 * G);

    let docs = b.dir(r, "Documents");
    b.spread(docs, "doc", "pdf", 80, 100_000, 8 * M);

    let rust = b.path(r, ".rustup/toolchains");
    for tc in ["stable-x86_64-unknown-linux-gnu", "nightly-x86_64-unknown-linux-gnu"] {
        let d = b.dir(rust, tc);
        b.spread(d, "lib", "so", 20, 20 * M, 120 * M);
    }
    let cargo = b.path(r, ".cargo/registry");
    b.spread(cargo, "crate", "crate", 200, 100_000, 12 * M);
    let npm = b.path(r, ".npm/_cacache");
    b.spread(npm, "content", "bin", 200, 100_000, 6 * M);
    let mail = b.path(r, ".thunderbird/profile");
    b.spread(mail, "INBOX", "mbox", 6, 200 * M, 900 * M);
    let mut t = b.t;
    t.nodes[ROOT as usize].mtime = 1_764_400_000;
    t.denied = 2;
    t.finish();
    t
}
