//! Finds where a rendered class list was written.

use std::collections::HashSet;
use std::path::Path;

pub struct Index {
    files: Vec<(String, String)>,
    stories: Vec<String>,
}

const EXTENSIONS: &[&str] = &[
    "svelte", "tsx", "jsx", "vue", "ts", "js", "astro", "html", "css",
];

impl Index {
    pub fn build(root: &Path) -> Index {
        let (stories, files): (Vec<_>, Vec<_>) = ignore::WalkBuilder::new(root)
            .build()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| EXTENSIONS.contains(&e))
                    && !entry.file_name().to_string_lossy().contains(".test.")
            })
            .filter_map(|entry| {
                let path = entry
                    .path()
                    .strip_prefix(root)
                    .unwrap_or(entry.path())
                    .display()
                    .to_string();
                Some((path, std::fs::read_to_string(entry.path()).ok()?))
            })
            .partition(|(path, _): &(String, String)| path.contains(".stories."));
        Index {
            files,
            stories: stories.into_iter().map(|(_, text)| text).collect(),
        }
    }

    /// Whether the class list was written in a story and nowhere else, so the
    /// element is demo scaffolding and does not ship. Components often compose
    /// their list from parts, so a place using every class may have made it.
    pub fn only_in_stories(&self, class: &str) -> bool {
        let classes = without_scopes(class);
        classes.len() > 1
            && self
                .stories
                .iter()
                .any(|text| text.contains(&classes.join(" ")))
            && !self.files.iter().any(|(_, text)| composes(text, &classes))
    }

    /// The line sharing the longest run of consecutive classes with the element.
    /// Component helpers merge class lists, so an exact match is not required.
    pub fn locate(&self, class: &str) -> Option<String> {
        let classes = without_scopes(class);
        // A class with its own CSS rule names its owner directly.
        for class in &classes {
            for (path, text) in &self.files {
                let rule = text
                    .find(&format!(".{class} {{"))
                    .or_else(|| text.find(&format!(".{class},")));
                if let Some(at) = rule {
                    return Some(format!("{path}:{}", text[..at].matches('\n').count() + 1));
                }
            }
        }
        for length in (1..=classes.len()).rev() {
            for run in classes.windows(length) {
                let needle = run.join(" ");
                // A lone utility class such as `flex` says nothing about origin.
                if length < 3 && needle.len() < 12 && length < classes.len() {
                    continue;
                }
                let mut found = None;
                let mut total = 0;
                for (path, text) in &self.files {
                    for (at, _) in text.match_indices(&needle) {
                        total += 1;
                        found.get_or_insert_with(|| {
                            format!("{path}:{}", text[..at].matches('\n').count() + 1)
                        });
                    }
                }
                if total > 0 && total <= 8 {
                    let more = if total > 1 {
                        format!(" (+{} more)", total - 1)
                    } else {
                        String::new()
                    };
                    return found.map(|place| place + &more);
                }
            }
        }
        None
    }
}

/// Whether a few neighbouring lines name every class.
fn composes(text: &str, classes: &[&str]) -> bool {
    const LINES: usize = 8;
    if !classes.iter().all(|class| text.contains(class)) {
        return false;
    }
    let lines: Vec<HashSet<&str>> = text
        .lines()
        .map(|line| {
            line.split(|c: char| c.is_whitespace() || "\"'`{}<>=,;".contains(c))
                .collect()
        })
        .collect();
    lines.windows(LINES.min(lines.len())).any(|near| {
        classes
            .iter()
            .all(|class| near.iter().any(|line| line.contains(class)))
    })
}

/// Drops the hash classes Svelte adds to scope styles.
fn without_scopes(class: &str) -> Vec<&str> {
    class
        .split_whitespace()
        .filter(|c| !c.starts_with("svelte-"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drops_markup_that_no_component_can_produce() {
        let index = Index {
            files: vec![(
                "Card.tsx".into(),
                "cn('card', outlined && 'bordered')\n.demo\n\n\n\n\n\n\n\n\n<i class='frame'>"
                    .into(),
            )],
            stories: vec!["<div class=\"card bordered\"><div class=\"demo frame\">".into()],
        };
        assert!(!index.only_in_stories("card bordered"));
        assert!(index.only_in_stories("demo frame"));
    }
}
