//! A made-up café app with a real git history, in a temp folder. Every button works on it, and nothing
//! outside the folder can change.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::format::now;

const MARI: &str = "Mari Tamm <mari@kohvik.test>";
const JAAN: &str = "Jaan Kask <jaan@kohvik.test>";
const LIIS: &str = "Liis Saar <liis@kohvik.test>";
const KRISTJAN: &str = "Kristjan Põld <kristjan@kohvik.test>";

enum Edit {
    New(&'static str),
    Swap(&'static str, &'static str),
}
use Edit::{New, Swap};

/// One commit: its branch, author, age in hours, subject and edits. A new branch starts at `main`.
/// `merge` brings in another branch.
struct Step {
    on: &'static str,
    who: &'static str,
    ago: f32,
    subject: &'static str,
    merge: Option<&'static str>,
    edits: &'static [(&'static str, Edit)],
}

const fn step(
    on: &'static str,
    who: &'static str,
    ago: f32,
    subject: &'static str,
    edits: &'static [(&'static str, Edit)],
) -> Step {
    Step { on, who, ago, subject, merge: None, edits }
}

const fn merge(on: &'static str, who: &'static str, ago: f32, subject: &'static str, from: &'static str) -> Step {
    Step { on, who, ago, subject, merge: Some(from), edits: &[] }
}

const ORDERS: &str = r#"import { find } from "./menu";
import { save } from "./store";

export type Line = { item: string; count: number };
export type Order = { id: number; lines: Line[]; paid: boolean };

let next = 1;

export function open(lines: Line[]): Order {
  const order = { id: next++, lines, paid: false };
  save(order);
  return order;
}

export function total(order: Order): number {
  let sum = 0;
  for (const line of order.lines) {
    sum += find(line.item).price * line.count;
  }
  return sum;
}

export function close(order: Order) {
  order.paid = true;
  save(order);
}
"#;

const MENU: &str = r#"export type Item = { name: string; price: number };

export const menu: Item[] = [
  { name: "Filter coffee", price: 280 },
  { name: "Cappuccino", price: 390 },
  { name: "Kringel", price: 340 },
  { name: "Kama cake", price: 520 },
];

export function find(name: string): Item {
  const item = menu.find((x) => x.name === name);
  if (!item) throw new Error(`not on the menu: ${name}`);
  return item;
}

export function price(cents: number): string {
  return (cents / 100).toFixed(2) + " €";
}
"#;

const STEPS: &[Step] = &[
    step(
        "main",
        MARI,
        509.0,
        "chore: start the project",
        &[
            ("README.md", New("# Kohvik\n\nOrders for a small café in Telliskivi.\n")),
            (
                "package.json",
                New("{\n  \"name\": \"kohvik\",\n  \"dependencies\": {\n    \"hono\": \"4.6.1\"\n  }\n}\n"),
            ),
            (
                "src/store.ts",
                New("const rows = new Map();\n\nexport function save(row) {\n  rows.set(row.id, row);\n}\n"),
            ),
        ],
    ),
    step("main", MARI, 486.0, "feat: list the menu", &[("src/menu.ts", New(MENU))]),
    step("main", JAAN, 462.0, "feat: take an order", &[("src/orders.ts", New(ORDERS))]),
    step(
        "main",
        LIIS,
        437.0,
        "style: set the page font",
        &[(
            "public/style.css",
            New("body {\n  font: 16px/1.5 Geist, sans-serif;\n  margin: 0 auto;\n  max-width: 42rem;\n}\n"),
        )],
    ),
    step(
        "card-payments",
        JAAN,
        413.0,
        "feat: pay by card",
        &[(
            "src/payments.ts",
            New(
                "import { close, total, type Order } from \"./orders\";\n\nexport async function pay(order: Order, card: string) {\n  const answer = await charge(card, total(order));\n  if (!answer.ok) throw new Error(answer.reason);\n  close(order);\n}\n",
            ),
        )],
    ),
    step(
        "main",
        LIIS,
        401.0,
        "fix: show prices with a comma",
        &[("src/menu.ts", Swap("(cents / 100).toFixed(2) + ", "(cents / 100).toFixed(2).replace(\".\", \",\") + "))],
    ),
    step(
        "card-payments",
        JAAN,
        390.0,
        "test: pay with a declined card",
        &[(
            "test/payments.test.ts",
            New(
                "test(\"a declined card leaves the order open\", async () => {\n  const order = open([{ item: \"Kringel\", count: 2 }]);\n  await expect(pay(order, \"declined\")).rejects.toThrow();\n  expect(order.paid).toBe(false);\n});\n",
            ),
        )],
    ),
    step(
        "opening-hours",
        KRISTJAN,
        366.0,
        "feat: read the opening hours from a file",
        &[
            ("data/hours.json", New("{\n  \"mon\": [8, 18],\n  \"fri\": [8, 24],\n  \"sun\": [10, 16]\n}\n")),
            (
                "src/hours.ts",
                New(
                    "import hours from \"../data/hours.json\";\n\nexport function isOpen(day: string, hour: number) {\n  const [from, to] = hours[day] ?? [0, 0];\n  return hour >= from && hour <= to;\n}\n",
                ),
            ),
        ],
    ),
    merge("main", MARI, 341.0, "Merge branch 'card-payments'", "card-payments"),
    step(
        "opening-hours",
        KRISTJAN,
        330.0,
        "fix: close on the hour",
        &[("src/hours.ts", Swap("hour <= to", "hour < to"))],
    ),
    step(
        "main",
        LIIS,
        317.0,
        "feat: mark what is sold out",
        &[("src/menu.ts", Swap("price: number };", "price: number; soldOut?: boolean };"))],
    ),
    merge("main", MARI, 294.0, "Merge branch 'opening-hours'", "opening-hours"),
    step(
        "main",
        MARI,
        270.0,
        "docs: say how to run it",
        &[("README.md", Swap("Telliskivi.\n", "Telliskivi.\n\n## Run it\n\n    pnpm install\n    pnpm dev\n"))],
    ),
    step(
        "kitchen-screen",
        LIIS,
        245.0,
        "feat: show new orders in the kitchen",
        &[(
            "src/kitchen.ts",
            New(
                "import type { Order } from \"./orders\";\n\nconst waiting: Order[] = [];\n\nexport function show(order: Order) {\n  waiting.push(order);\n  render(waiting);\n}\n",
            ),
        )],
    ),
    step(
        "loyalty-stamps",
        KRISTJAN,
        229.0,
        "feat: count stamps per customer",
        &[(
            "src/stamps.ts",
            New(
                "const stamps = new Map<string, number>();\n\nexport function stamp(phone: string, coffees: number) {\n  stamps.set(phone, (stamps.get(phone) ?? 0) + coffees);\n}\n",
            ),
        )],
    ),
    step(
        "main",
        JAAN,
        220.0,
        "fix: round cash totals to 5 cents",
        &[(
            "src/orders.ts",
            Swap(
                "export function close(",
                "export function cash(order: Order): number {\n  return Math.round(total(order) / 5) * 5;\n}\n\nexport function close(",
            ),
        )],
    ),
    step(
        "kitchen-screen",
        LIIS,
        197.0,
        "feat: beep when an order comes in",
        &[("src/kitchen.ts", Swap("  render(waiting);\n", "  render(waiting);\n  beep();\n"))],
    ),
    step(
        "loyalty-stamps",
        KRISTJAN,
        182.0,
        "feat: give the tenth coffee for free",
        &[(
            "src/stamps.ts",
            Swap(
                "(phone) ?? 0) + coffees);\n}\n",
                "(phone) ?? 0) + coffees);\n}\n\nexport function free(phone: string) {\n  return Math.floor((stamps.get(phone) ?? 0) / 10);\n}\n",
            ),
        )],
    ),
    merge("kitchen-screen", LIIS, 171.0, "Merge branch 'main' into kitchen-screen", "main"),
    step("main", MARI, 149.0, "chore: update hono", &[("package.json", Swap("4.6.1", "4.6.14"))]),
    step(
        "kitchen-screen",
        LIIS,
        122.0,
        "fix: keep the order list after a reload",
        &[(
            "src/kitchen.ts",
            Swap("const waiting: Order[] = [];", "const waiting: Order[] = load(\"waiting\") ?? [];"),
        )],
    ),
    merge("main", MARI, 109.0, "Merge branch 'kitchen-screen'", "kitchen-screen"),
    step(
        "loyalty-stamps",
        KRISTJAN,
        97.0,
        "test: count stamps over a month",
        &[(
            "test/stamps.test.ts",
            New(
                "test(\"ten coffees give one free\", () => {\n  stamp(\"5551 2047\", 10);\n  expect(free(\"5551 2047\")).toBe(1);\n});\n",
            ),
        )],
    ),
    step(
        "table-codes",
        JAAN,
        74.0,
        "feat: order from a QR code on the table",
        &[(
            "src/tables.ts",
            New("export function link(table: number) {\n  return `https://kohvik.test/t/${table}`;\n}\n"),
        )],
    ),
    step(
        "main",
        LIIS,
        51.0,
        "fix: write the receipt in Estonian",
        &[(
            "src/receipt.ts",
            New(
                "import { price } from \"./menu\";\nimport { total, type Order } from \"./orders\";\n\nexport function receipt(order: Order): string {\n  const lines = order.lines.map((l) => `${l.count} x ${l.item}`);\n  return [...lines, `Kokku ${price(total(order))}`, \"Aitäh!\"].join(\"\\n\");\n}\n",
            ),
        )],
    ),
    step(
        "table-codes",
        JAAN,
        28.0,
        "feat: put the table number on the order",
        &[(
            "src/tables.ts",
            Swap("export function link", "export const at = new Map<number, number>();\n\nexport function link"),
        )],
    ),
    step(
        "loyalty-stamps",
        KRISTJAN,
        21.0,
        "fix: do not count refunded orders",
        &[(
            "src/stamps.ts",
            Swap("coffees: number) {\n", "coffees: number, refunded = false) {\n  if (refunded) return;\n"),
        )],
    ),
    step(
        "main",
        MARI,
        6.0,
        "feat: remember the last order",
        &[(
            "src/store.ts",
            Swap(
                "const rows = new Map();\n",
                "const rows = new Map();\n\nexport const last = () => [...rows.values()].at(-1);\n",
            ),
        )],
    ),
    step(
        "table-codes",
        JAAN,
        3.4,
        "feat: print the codes as a PDF",
        &[(
            "src/print.ts",
            New(
                "import { link } from \"./tables\";\n\nexport function sheet(tables: number) {\n  return Array.from({ length: tables }, (_, i) => qr(link(i + 1)));\n}\n",
            ),
        )],
    ),
    step(
        "main",
        MARI,
        0.9,
        "fix: send the receipt once",
        &[(
            "src/payments.ts",
            Swap("  close(order);\n", "  if (order.paid) return;\n  close(order);\n  await send(receipt(order));\n"),
        )],
    ),
    step(
        "main",
        MARI,
        0.2,
        "feat: ask for a tip after the payment",
        &[
            (
                "src/tips.ts",
                New(
                    "export const tips = [0, 5, 10];\n\nexport function withTip(cents: number, percent: number) {\n  return Math.round(cents * (1 + percent / 100));\n}\n",
                ),
            ),
            ("src/payments.ts", Swap("total(order));", "withTip(total(order), order.tip));")),
        ],
    ),
];

type Files = BTreeMap<&'static str, String>;

/// Fast-import input for every step. The marks are the step numbers, from 1.
fn stream(now: i64) -> String {
    let mut out = String::new();
    // Each branch: its files, its last mark, and the files of main it was last level with.
    let mut branches: BTreeMap<&str, (Files, usize, Files)> = BTreeMap::new();
    for (i, s) in STEPS.iter().enumerate() {
        let main = branches.get("main").cloned().unwrap_or_default();
        let (mut files, tip, mut base) =
            branches.get(s.on).cloned().unwrap_or_else(|| (main.0.clone(), main.1, main.0.clone()));
        let mut second = None;
        if let Some(from) = s.merge {
            let (theirs, mark, their_base) = branches[from].clone();
            // The other side of a merge into a branch is main, and the branch knows where it left main.
            let since = if s.on == "main" { &their_base } else { &base };
            for (path, text) in &theirs {
                if since.get(path) != Some(text) {
                    files.insert(path, text.clone());
                }
            }
            if s.on != "main" {
                base = theirs;
            }
            second = Some(mark);
        }
        for (path, edit) in s.edits {
            match edit {
                New(text) => _ = files.insert(path, text.to_string()),
                Swap(old, new) => {
                    let text = files.get_mut(path).expect("the file is there");
                    assert!(text.contains(old), "{}: {path} has no {old:?}", s.subject);
                    *text = text.replacen(old, new, 1);
                }
            }
        }
        let at = now - (s.ago * 3600.0) as i64;
        let who = s.who;
        let _ = write!(out, "commit refs/heads/{}\nmark :{}\nauthor {who} {at} +0200\n", s.on, i + 1);
        let _ = write!(out, "committer {who} {at} +0200\ndata {}\n{}\n", s.subject.len(), s.subject);
        for (word, mark) in [("from", Some(tip).filter(|t| *t > 0)), ("merge", second)] {
            if let Some(m) = mark {
                let _ = writeln!(out, "{word} :{m}");
            }
        }
        out.push_str("deleteall\n");
        for (path, text) in &files {
            let _ = write!(out, "M 100644 inline {path}\ndata {}\n{text}\n", text.len());
        }
        branches.insert(s.on, (files, i + 1, base));
    }
    let mark = |subject: &str| STEPS.iter().position(|s| s.subject == subject).expect("a step") + 1;
    for (name, subject) in [
        ("refs/tags/v0.1.0", "style: set the page font"),
        ("refs/tags/v0.2.0", "Merge branch 'opening-hours'"),
        ("refs/tags/v0.3.0", "Merge branch 'kitchen-screen'"),
        ("refs/demo/main", "feat: remember the last order"),
        ("refs/demo/table-codes", "feat: print the codes as a PDF"),
        ("refs/demo/loyalty-stamps", "fix: do not count refunded orders"),
        // One commit behind origin, so Pull has something to do.
        ("refs/heads/loyalty-stamps", "test: count stamps over a month"),
    ] {
        let _ = write!(out, "reset {name}\nfrom :{}\n\n", mark(subject));
    }
    let late = now - 900;
    let who = LIIS;
    let _ = write!(out, "commit refs/demo-late/main\nauthor {who} {late} +0200\ncommitter {who} {late} +0200\n");
    let subject = "style: make the total larger on phones";
    let css = "@media (max-width: 30rem) {\n  .total {\n    font-size: 1.5rem;\n  }\n}\n";
    let _ = write!(out, "data {}\n{subject}\nfrom :{}\n", subject.len(), mark("feat: remember the last order"));
    let _ = write!(out, "M 100644 inline public/phone.css\ndata {}\n{css}\n", css.len());
    out
}

/// Runs git away from the person's own settings, so no hook, template or signing key gets in the way.
pub fn git(dir: &Path, args: &[&str], stdin: &[u8]) -> Result<String, String> {
    let mut c = Command::new("git");
    c.current_dir(dir).args(args);
    c.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
    for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        c.env_remove(k);
    }
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(stdin);
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)))
    }
}

/// An empty repository that uses nothing from the person's git settings.
pub fn init(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    git(dir, &["init", "-q", "--template=", "-b", "main"], b"")?;
    let no_hooks = dir.join(".git/no-hooks").to_string_lossy().to_string();
    for (k, v) in [
        ("user.name", "Mari Tamm"),
        ("user.email", "mari@kohvik.test"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.hooksPath", &no_hooks),
        ("core.autocrlf", "false"),
        ("gc.auto", "0"),
    ] {
        git(dir, &["config", k, v], b"")?;
    }
    Ok(())
}

/// The folder of this run's demo.
pub fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("bough-demo-{}", std::process::id()))
}

/// Builds the demo in `dir`: a repository, and the `origin` it pushes to. Returns the repository.
pub fn make(dir: &Path) -> Result<PathBuf, String> {
    let repo = dir.join("kohvik");
    let _ = std::fs::remove_dir_all(dir);
    init(&repo)?;
    let run = |args: &[&str]| git(&repo, args, b"");
    git(&repo, &["fast-import", "--quiet"], stream(now()).as_bytes())?;
    run(&["init", "-q", "--bare", "--template=", "-b", "main", "../origin.git"])?;
    run(&["remote", "add", "origin", "../origin.git"])?;
    run(&["push", "-q", "origin", "refs/demo/*:refs/heads/*", "--tags"])?;
    run(&["fetch", "-q", "origin"])?;
    // After the fetch, so the Fetch button finds a new commit.
    git(&dir.join("origin.git"), &["fetch", "-q", "../kohvik", "refs/demo-late/main:refs/heads/main"], b"")?;
    for r in ["refs/demo/main", "refs/demo/table-codes", "refs/demo/loyalty-stamps", "refs/demo-late/main"] {
        run(&["update-ref", "-d", r])?;
    }
    for b in ["card-payments", "opening-hours", "table-codes"] {
        run(&["branch", "-q", "-D", b])?;
    }
    for b in ["main", "loyalty-stamps"] {
        run(&["branch", "-q", &format!("--set-upstream-to=origin/{b}"), b])?;
    }
    run(&["reset", "-q", "--hard", "main"])?;

    let edit = |path: &str, swaps: &[(&str, &str)]| -> Result<(), String> {
        let file = repo.join(path);
        let mut text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        for (old, new) in swaps {
            assert!(text.contains(old), "{path} has no {old:?}");
            text = text.replacen(old, new, 1);
        }
        std::fs::write(&file, text).map_err(|e| e.to_string())
    };
    edit(
        "public/style.css",
        &[("  max-width: 42rem;\n", "  max-width: 42rem;\n  color: #e0def4;\n  background: #191724;\n")],
    )?;
    run(&["stash", "push", "-q", "-m", "try a dark menu page"])?;

    edit("src/receipt.ts", &[("\"Aitäh!\"]", "\"Aitäh! Kohtumiseni!\"]")])?;
    run(&["add", "src/receipt.ts"])?;
    edit(
        "src/orders.ts",
        &[
            ("paid: boolean };", "paid: boolean; tip: number };"),
            ("lines, paid: false };", "lines, paid: false, tip: 0 };"),
            ("  order.paid = true;\n", "  order.paid = true;\n  order.closedAt = new Date();\n"),
        ],
    )?;
    let tips = "test(\"a 10% tip on 3,90 €\", () => {\n  expect(withTip(390, 10)).toBe(429);\n});\n";
    std::fs::write(repo.join("test/tips.test.ts"), tips).map_err(|e| e.to_string())?;
    Ok(repo)
}
