use crate::allow::Accepted;
use crate::model::Page;
use crate::snapshot::State;
use crate::{CheckArgs, Finding};
use anyhow::Result;
use std::collections::BTreeMap;
use std::path::Path;

/// What was and was not rendered, so silence is never mistaken for a pass.
#[derive(Default, serde::Serialize)]
pub struct Coverage {
    pub rendered: usize,
    /// The page rendered, but one of its scripts or a story's scripted
    /// interaction did not finish.
    pub partial: Vec<String>,
    /// Rendered without error yet painted no text or image, such as an app that
    /// waits for its backend.
    pub blank: Vec<String>,
    pub failed: Vec<String>,
    /// Findings dropped because their markup exists only in a story file.
    pub story_markup: usize,
}

impl Coverage {
    pub fn add(&mut self, states: &[State]) {
        for state in states {
            match state.status.as_str() {
                "rendered" => self.rendered += 1,
                "play-failed" | "timeout" | "script-error" => self.partial.push(
                    format!("{} ({}) {}", state.id, state.status, state.note)
                        .trim()
                        .into(),
                ),
                _ => self
                    .failed
                    .push(format!("{} {}", state.id, state.note).trim().into()),
            }
        }
    }
}

pub fn print(
    args: &CheckArgs,
    findings: &[Finding],
    coverage: &Coverage,
    accepted: &[Accepted],
) -> Result<()> {
    if args.format == "json" {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({ "coverage": coverage, "findings": findings, "accepted": accepted })
            )?
        );
        return Ok(());
    }
    let mut by_rule: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
    for finding in findings {
        by_rule.entry(&finding.rule).or_default().push(finding);
    }
    for (rule, mut group) in by_rule {
        group.sort_by_key(|f| std::cmp::Reverse(f.count));
        println!("{rule} ({})", group.len());
        for f in group {
            let place = f.source.as_deref().unwrap_or(&f.story_file);
            println!(
                "  {place}\n    {}\n    {} [{} @{}px, seen {}x]",
                f.message, f.element, f.state, f.width, f.count
            );
        }
        println!();
    }
    println!(
        "{} finding{}; {} states rendered, {} partly, {} blank, {} failed",
        findings.len(),
        if findings.len() == 1 { "" } else { "s" },
        coverage.rendered,
        coverage.partial.len(),
        coverage.blank.len(),
        coverage.failed.len()
    );
    if coverage.story_markup > 0 {
        println!(
            "  {} more in markup that exists only in stories",
            coverage.story_markup
        );
    }
    for entry in accepted {
        let note = if entry.count == 0 {
            " (matches nothing now; remove it)"
        } else {
            ""
        };
        println!(
            "  accepted {} x{} on `{}`: {}{note}",
            entry.rule, entry.count, entry.element, entry.reason
        );
    }
    for state in &coverage.partial {
        println!("  partly rendered: {state}");
    }
    for state in &coverage.blank {
        println!("  blank, not checked: {state}");
    }
    for state in &coverage.failed {
        println!("  not checked: {state}");
    }
    Ok(())
}

pub fn dump(dir: &Path, state: &State, document: &str, page: &Page) {
    let rows: Vec<serde_json::Value> = page
        .els
        .iter()
        .filter(|el| el.tag != "::pseudo")
        .map(|el| {
            serde_json::json!({
                "tag": el.tag, "class": el.class, "shown": el.shown(),
                "rect": [el.rect.x, el.rect.y, el.rect.w, el.rect.h],
                "surface": el.is_surface(), "borders": el.border_sides(),
            })
        })
        .collect();
    let name = format!("{}@{}.json", state.id.replace('/', "_"), state.width);
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(
        dir.join(&name),
        serde_json::to_vec(&rows).unwrap_or_default(),
    );
    let _ = std::fs::write(dir.join(name).with_extension("html"), document);
}
