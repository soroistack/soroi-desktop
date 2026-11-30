//! `--demo`: a made-up home folder in the temp folder, so screenshots show no real files.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const DAY: u64 = 86_400;

/// Builds the demo folder again and returns its home and trash folders.
pub fn build() -> std::io::Result<(PathBuf, PathBuf)> {
    let root = std::env::temp_dir().join("burrow-demo");
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let trash = root.join("Trash");

    text(&home.join("README.md"), README, 2 * DAY)?;
    text(&home.join("notes.txt"), "Call the landlord about the radiator.\nRenew the bike insurance before the 15th.\n", 3600)?;
    text(&home.join(".bashrc"), "export EDITOR=nvim\nalias ll='ls -la'\n", 90 * DAY)?;
    text(&home.join(".config/burrow/settings"), "theme=system\n", 4 * DAY)?;

    text(&home.join("Desktop/todo.md"), "- [ ] Book the dentist\n- [x] Send the Q3 report\n", 5 * DAY)?;

    let docs = home.join("Documents");
    for (i, m) in ["07", "08", "09", "10", "11"].iter().enumerate() {
        blob(&docs.join(format!("Invoices/invoice-2026-{m}.pdf")), 84_000 + i as u64 * 3_100, (150 - 30 * i as u64) * DAY)?;
    }
    blob(&docs.join("Lease agreement.pdf"), 1_480_000, 400 * DAY)?;
    blob(&docs.join("Budget 2026.xlsx"), 46_000, 12 * DAY)?;
    blob(&docs.join("Tax return 2025.pdf"), 312_000, 210 * DAY)?;
    blob(&docs.join("Talk slides.pptx"), 8_400_000, 30 * DAY)?;
    text(&docs.join("Reading list.md"), "# Reading list\n\n1. The Overstory\n2. Piranesi\n3. A Psalm for the Wild-Built\n", 8 * DAY)?;
    text(&docs.join("Recipes/Sourdough.md"), "# Sourdough\n\n500 g flour, 350 g water, 100 g starter, 10 g salt.\n", 60 * DAY)?;

    let dl = home.join("Downloads");
    blob(&dl.join("archlinux-2026.11.01-x86_64.iso"), 1_310_000_000, 29 * DAY)?;
    blob(&dl.join("JetBrainsMono-2.304.zip"), 5_600_000, 44 * DAY)?;
    blob(&dl.join("statement-november.pdf"), 220_000, 2 * DAY)?;
    blob(&dl.join("photos-export.tar.gz"), 734_000_000, 6 * DAY)?;
    text(&dl.join("install.sh"), "#!/bin/sh\nset -e\necho installing\n", 20 * DAY)?;

    let pics = home.join("Pictures");
    let scenes = [
        ("Harbour at dusk.png", [(38, 33, 72), (235, 111, 146), (246, 193, 119)], 3 * DAY),
        ("Forest trail.png", [(25, 40, 48), (156, 207, 216), (49, 116, 143)], 9 * DAY),
        ("Northern lights.png", [(16, 18, 36), (62, 143, 176), (196, 167, 231)], 21 * DAY),
        ("Sand dunes.png", [(80, 48, 60), (234, 154, 151), (246, 193, 119)], 47 * DAY),
        ("Winter lake.png", [(52, 58, 82), (224, 222, 244), (156, 207, 216)], 80 * DAY),
    ];
    for (i, (name, colors, age)) in scenes.iter().enumerate() {
        landscape(&pics.join(name), *colors, i as f32, *age)?;
    }
    fs::create_dir_all(pics.join("Screenshots"))?;
    landscape(&pics.join("Screenshots/2026-11-28 10-14.png"), [(25, 23, 36), (196, 167, 231), (156, 207, 216)], 7.0, 2 * DAY)?;

    let music = home.join("Music");
    for (i, t) in ["01 Morning.flac", "02 Harbour.flac", "03 Long road home.flac"].iter().enumerate() {
        blob(&music.join("Quiet Coast").join(t), 31_000_000 + i as u64 * 4_000_000, 300 * DAY)?;
    }
    blob(&home.join("Videos/Ferry crossing.mp4"), 412_000_000, 120 * DAY)?;

    let code = home.join("Code/soroi-desktop");
    text(&code.join("Cargo.toml"), "[workspace]\nresolver = \"3\"\nmembers = [\"apps/*\", \"crates/*\"]\n", DAY)?;
    text(&code.join("README.md"), "# Soroi Desktop\n\nSmall, fast desktop apps for Linux.\n", DAY)?;
    text(&code.join("apps/burrow/src/main.rs"), "fn main() {\n    println!(\"burrow\");\n}\n", 3600)?;

    text(&trash.join("files/old-draft.md"), "An old draft.\n", 4 * DAY)?;
    text(
        &trash.join("info/old-draft.md.trashinfo"),
        &format!("[Trash Info]\nPath={}\nDeletionDate=2026-11-26T09:12:00\n", home.join("Documents/old-draft.md").display()),
        4 * DAY,
    )?;

    // Folder dates follow their newest file, like on a real disk. Deepest folders first.
    let mut dirs = Vec::new();
    collect_dirs(&root, &mut dirs);
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let newest = fs::read_dir(&d).ok().into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()?.modified().ok()).max();
        if let Some(t) = newest {
            let _ = File::open(&d).and_then(|f| f.set_modified(t));
        }
    }
    Ok((home, trash))
}

const README: &str = "# Home\n\nThis is a made-up home folder for Burrow's demo mode.\n\n\
- Pictures has a few images to preview.\n\
- Downloads has large files to copy around.\n\
- Trash has one item to restore.\n";

fn collect_dirs(d: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            collect_dirs(&e.path(), out);
            out.push(e.path());
        }
    }
}

fn ago(age: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(age)
}

fn create(path: &Path) -> std::io::Result<File> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    File::create(path)
}

fn text(path: &Path, body: &str, age: u64) -> std::io::Result<()> {
    let f = create(path)?;
    std::io::Write::write_all(&mut &f, body.as_bytes())?;
    f.set_modified(ago(age))
}

/// A sparse file of `size` bytes. It shows the size but takes no disk space.
fn blob(path: &Path, size: u64, age: u64) -> std::io::Result<()> {
    let f = create(path)?;
    f.set_len(size)?;
    f.set_modified(ago(age))
}

/// A small painted landscape: a sky gradient, a sun and three hill layers.
fn landscape(path: &Path, [top, low, sun]: [(u8, u8, u8); 3], seed: f32, age: u64) -> std::io::Result<()> {
    let (w, h) = (960usize, 640usize);
    let mix = |a: (u8, u8, u8), b: (u8, u8, u8), k: f32| {
        let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k.clamp(0.0, 1.0)) as u8;
        [m(a.0, b.0), m(a.1, b.1), m(a.2, b.2)]
    };
    let (sx, sy, sr) = (w as f32 * (0.25 + 0.1 * seed % 0.5), h as f32 * 0.42, 54.0);
    let mut px = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32, y as f32);
            let mut c = mix(top, low, fy / h as f32 * 1.3);
            let d = ((fx - sx).powi(2) + (fy - sy).powi(2)).sqrt();
            if d < sr {
                c = mix((sun.0, sun.1, sun.2), (255, 255, 255), 0.15);
            } else if d < sr * 3.0 {
                c = mix((c[0], c[1], c[2]), sun, 0.25 * (1.0 - (d - sr) / (sr * 2.0)));
            }
            for layer in 0..3 {
                let l = layer as f32;
                let base = h as f32 * (0.58 + 0.12 * l);
                let ridge = base
                    - 60.0 * ((fx / (170.0 - 30.0 * l)) + seed * 1.7 + l).sin()
                    - 25.0 * ((fx / (53.0 + 9.0 * l)) + seed * 3.1).sin();
                if fy > ridge {
                    c = mix(top, (10, 10, 16), 0.35 + 0.22 * l);
                }
            }
            px[(y * w + x) * 3..][..3].copy_from_slice(&c);
        }
    }
    let f = create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(&f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(std::io::Error::other)?;
    wr.write_image_data(&px).map_err(std::io::Error::other)?;
    wr.finish().map_err(std::io::Error::other)?;
    f.set_modified(ago(age))
}
