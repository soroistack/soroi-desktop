//! Made-up pages for `--demo` and screenshots. Works like the API, in memory.

use serde_json::Value;

use crate::api::{ApiError, Hit, Page, Result, Summary};
use crate::doc::{self, Links};
use crate::format;
use crate::plan::{self, Plan, When};

struct DemoPage {
    id: String,
    title: String,
    doc: Value,
    share_id: Option<String>,
    updated: i64,
    plan: Plan,
}

pub struct Demo {
    pages: Vec<DemoPage>,
    next: u32,
}

const IMAGE: &str = "/files/d0000000-0000-4000-8000-0000000000aa";

const PAGES: [(&str, i64, &str); 6] = [
    (
        "Product roadmap",
        240,
        "## Now\n- Ship the desktop app to the whole team\n- Page links in **search results**\n  - show the linked title, not the id\n- Faster image upload, see [[Launch checklist]]\n\n## Next\n1. Offline drafts\n2. Share a page with one person\n\n> Keep Notes lean: pages, links, images. Nothing else.\n\n![Weekly active editors](/files/d0000000-0000-4000-8000-0000000000aa)\n\nNotes from the last review are in [[Design review notes]].",
    ),
    (
        "Launch checklist",
        3_600 * 3,
        "# Launch checklist\n1. Run `pnpm test` and `cargo test`\n2. ~~Write the changelog~~ done\n3. Post in **#general** with a link to [the download page](https://notes.soroi.dev/desktop)\n\nOwner: Mari. Back to [[Product roadmap]].",
    ),
    (
        "Design review notes",
        86_400 + 4_000,
        "Reviewed the editor with *Jaan* and *Liis*.\n\n- Headings need more room above them\n- The `[[` menu should show recent pages first\n- Images: drop, paste, or pick a file\n\n> \"It should open faster than the browser tab.\"",
    ),
    (
        "Reading list",
        86_400 * 3,
        "- [Local-first software](https://www.inkandswitch.com/local-first/)\n- [ProseMirror guide](https://prosemirror.net/docs/guide/)\n- <u>Finish</u> the egui text layout notes",
    ),
    (
        "Onboarding: first week",
        86_400 * 9,
        "## Day one\nGet a Soroi account, join the **Acme** workspace, read [[Product roadmap]].\n\n## Day two\nPair with Dev on a small fix.",
    ),
    (
        "Meeting 28 Nov",
        86_400 * 12,
        "Attendees: Mari, Dev, Jaan\n\n- Decided: desktop app reads the same pages as the web\n- Next meeting moves to Thursday",
    ),
];

fn id(n: u32) -> String {
    format!("d0000000-0000-4000-8000-{n:012x}")
}

/// Dates around today, so the sidebar always shows a plan.
fn demo_plan(title: &str) -> Plan {
    let today = plan::now().date();
    let timed = |days: i64, h: u32, end: Option<u32>| {
        let mut w = When::on(today + chrono::Duration::days(days));
        w.time = chrono::NaiveTime::from_hms_opt(h, 0, 0);
        w.remind = Some(10);
        w.with_end(end.map(|e| (w.date, chrono::NaiveTime::from_hms_opt(e, 30, 0))))
    };
    match title {
        "Product roadmap" => Plan {
            when: Some(timed(1, 10, Some(11))),
            done: None,
        },
        "Launch checklist" => Plan {
            when: Some(When::on(today + chrono::Duration::days(3))),
            done: Some(false),
        },
        "Reading list" => Plan {
            when: None,
            done: Some(false),
        },
        _ => Plan::default(),
    }
}

impl Demo {
    pub fn new() -> Demo {
        let now = format::now();
        let titles: Vec<(String, String)> = PAGES
            .iter()
            .enumerate()
            .map(|(i, (t, _, _))| (id(i as u32 + 1), t.to_string()))
            .collect();
        let links = Links::new(titles.clone());
        let pages = PAGES
            .iter()
            .enumerate()
            .map(|(i, (title, ago, md))| DemoPage {
                id: titles[i].0.clone(),
                title: title.to_string(),
                doc: doc::from_markdown(md, &links),
                share_id: (i == 1).then(|| "demo-share-link".to_string()),
                updated: now - ago,
                plan: demo_plan(title),
            })
            .collect();
        Demo { pages, next: 100 }
    }

    fn summary(p: &DemoPage) -> Summary {
        let text = doc::to_markdown(&p.doc, &Links::default());
        Summary {
            id: p.id.clone(),
            title: p.title.clone(),
            excerpt: text.chars().take(160).collect(),
            shared: p.share_id.is_some(),
            updated_at: format::iso(p.updated),
            plan: p.plan,
        }
    }

    fn find(&mut self, id: &str) -> Result<&mut DemoPage> {
        self.pages
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(ApiError::Server("Page not found.".into()))
    }

    pub fn list(&self) -> Vec<Summary> {
        let mut out: Vec<&DemoPage> = self.pages.iter().collect();
        out.sort_by_key(|p| -p.updated);
        out.into_iter().map(Demo::summary).collect()
    }

    pub fn get(&mut self, id: &str) -> Result<Page> {
        let backlinks = self
            .pages
            .iter()
            .filter(|p| doc::link_ids(&p.doc).iter().any(|l| l == id))
            .map(Demo::summary)
            .collect();
        let p = self.find(id)?;
        Ok(Page {
            id: p.id.clone(),
            title: p.title.clone(),
            doc: p.doc.clone(),
            share_id: p.share_id.clone(),
            updated_at: format::iso(p.updated),
            plan: p.plan,
            backlinks,
        })
    }

    pub fn create(&mut self, title: &str) -> Summary {
        self.next += 1;
        let p = DemoPage {
            id: id(self.next),
            title: title.to_string(),
            doc: doc::from_markdown("", &Links::default()),
            share_id: None,
            updated: format::now(),
            plan: Plan::default(),
        };
        let s = Demo::summary(&p);
        self.pages.push(p);
        s
    }

    pub fn update(&mut self, id: &str, title: Option<&str>, d: Option<&Value>) -> Result<Summary> {
        let p = self.find(id)?;
        if let Some(t) = title {
            p.title = t.to_string();
        }
        if let Some(d) = d {
            p.doc = d.clone();
        }
        p.updated = format::now();
        Ok(Demo::summary(p))
    }

    pub fn set_plan(&mut self, id: &str, plan: Plan) -> Result<Summary> {
        let p = self.find(id)?;
        p.plan = plan;
        Ok(Demo::summary(p))
    }

    pub fn remove(&mut self, id: &str) {
        self.pages.retain(|p| p.id != id);
    }

    pub fn search(&self, query: &str) -> Vec<Hit> {
        let q = query.to_lowercase();
        self.list()
            .into_iter()
            .filter(|s| s.title.to_lowercase().contains(&q) || s.excerpt.to_lowercase().contains(&q))
            .map(|s| {
                let snippet = s
                    .excerpt
                    .to_lowercase()
                    .contains(&q)
                    .then(|| s.excerpt.replace('\n', " ").chars().take(70).collect());
                Hit {
                    id: s.id,
                    title: s.title,
                    snippet,
                }
            })
            .collect()
    }

    pub fn set_shared(&mut self, id: &str, shared: bool) -> Result<Option<String>> {
        let p = self.find(id)?;
        p.share_id = shared.then(|| format!("demo{}", &p.id[30..]));
        Ok(p.share_id.clone())
    }

    pub fn file(&self, src: &str) -> Result<Vec<u8>> {
        if src == IMAGE {
            Ok(chart_png())
        } else {
            Err(ApiError::Server("The image is gone.".into()))
        }
    }
}

/// A bar chart in Rosé Pine colors, so screenshots show an image.
fn chart_png() -> Vec<u8> {
    let (w, h) = (1200u32, 520u32);
    let bars = [0.32, 0.41, 0.38, 0.52, 0.58, 0.55, 0.67, 0.74, 0.71, 0.83, 0.88, 0.95];
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut c = [0x1f, 0x1d, 0x2e];
            if y % 104 == 0 {
                c = [0x2a, 0x27, 0x3f];
            }
            let slot = (x as f32 - 60.0) / 90.0;
            if slot >= 0.0 && (slot as usize) < bars.len() && slot.fract() < 0.62 {
                let top = h as f32 * (1.0 - bars[slot as usize] * 0.86) - 20.0;
                if (y as f32) > top && y < h - 20 {
                    let k = (y as f32 - top) / (h as f32 - top);
                    let a = [0xc4, 0xa7, 0xe7];
                    let b = [0x9c, 0xcf, 0xd8];
                    for i in 0..3 {
                        c[i] = (a[i] as f32 * (1.0 - k) + b[i] as f32 * k) as u8;
                    }
                }
            }
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut wr) = enc.write_header() {
            let _ = wr.write_image_data(&px);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_pages_are_editable_and_linked() {
        let mut demo = Demo::new();
        let list = demo.list();
        assert_eq!(list[0].title, "Product roadmap");
        let links = Links::new(list.iter().map(|s| (s.id.clone(), s.title.clone())).collect());
        for s in &list {
            let page = demo.get(&s.id).unwrap();
            assert!(doc::editable(&page.doc, &links).is_some(), "{}", s.title);
        }
        let checklist = demo.get(&list[1].id).unwrap();
        assert!(checklist.backlinks.iter().any(|b| b.title == "Product roadmap"));
        assert!(!demo.file(IMAGE).unwrap().is_empty());
    }
}
