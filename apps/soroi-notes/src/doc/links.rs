//! Page links are `[[Title]]` in the editor and `{ type: "pageLink", attrs: { id } }` in the doc.

use std::collections::HashSet;

/// The pages a doc can link to, newest first, and the ids the page linked to when it loaded.
#[derive(Clone, Debug, Default)]
pub struct Links {
    pub pages: Vec<(String, String)>,
    pub preferred: HashSet<String>,
}

pub fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

fn same_title(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl Links {
    pub fn new(pages: Vec<(String, String)>) -> Links {
        Links {
            pages,
            preferred: HashSet::new(),
        }
    }

    pub fn title(&self, id: &str) -> Option<&str> {
        self.pages.iter().find(|(i, _)| i == id).map(|(_, t)| t.as_str())
    }

    /// The page a `[[label]]` points at. Pages the doc already linked to win over others with the same title.
    pub fn resolve(&self, label: &str) -> Option<String> {
        if is_uuid(label) {
            return Some(label.to_string());
        }
        if label.trim().is_empty() {
            return None;
        }
        let mut matches = self.pages.iter().filter(|(_, t)| same_title(t, label));
        let first = matches.clone().next();
        matches
            .find(|(id, _)| self.preferred.contains(id))
            .or(first)
            .map(|(id, _)| id.clone())
    }

    /// The label for a link. Falls back to the id when the title would point at another page.
    pub fn label(&self, id: &str) -> String {
        match self.title(id) {
            Some(t) if !t.contains("]]") && !t.contains('\n') && !t.trim().is_empty() && self.resolve(t).as_deref() == Some(id) => {
                t.to_string()
            }
            _ => id.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn titles_resolve_newest_first_unless_the_doc_linked_the_older_one() {
        let mut links = Links::new(vec![(A.into(), "Plan".into()), (B.into(), "plan".into())]);
        assert_eq!(links.resolve("PLAN").as_deref(), Some(A));
        assert_eq!(links.label(B), B);
        links.preferred.insert(B.into());
        assert_eq!(links.resolve("Plan").as_deref(), Some(B));
        assert_eq!(links.label(B), "plan");
    }

    #[test]
    fn missing_and_untitled_pages_use_the_id() {
        let links = Links::new(vec![(A.into(), "".into())]);
        assert_eq!(links.label(A), A);
        assert_eq!(links.label(B), B);
        assert_eq!(links.resolve(B).as_deref(), Some(B));
        assert_eq!(links.resolve("Nope"), None);
    }
}
