//! Findings a project has accepted, each with a written reason.

use crate::Finding;
use crate::rules::Rule;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::path::Path;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    allow: Vec<Allow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Allow {
    rule: String,
    /// Text contained in the element name, such as `.review-group`.
    element: String,
    reason: String,
}

/// How many findings each entry accepted, so stale entries are visible.
#[derive(serde::Serialize)]
pub struct Accepted {
    pub rule: String,
    pub element: String,
    pub reason: String,
    pub count: usize,
}

pub fn load(path: Option<&Path>) -> Result<Config> {
    let path = match path {
        Some(path) => path,
        None if Path::new("togi.toml").is_file() => Path::new("togi.toml"),
        None => return Ok(Config::default()),
    };
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let config: Config =
        toml::from_str(&text).with_context(|| format!("invalid {}", path.display()))?;
    for entry in &config.allow {
        ensure!(
            Rule::from_id(&entry.rule).is_some(),
            "unknown rule `{}` in {}",
            entry.rule,
            path.display()
        );
        ensure!(
            !entry.element.trim().is_empty(),
            "allow entry for `{}` needs an element",
            entry.rule
        );
        ensure!(
            !entry.reason.trim().is_empty(),
            "allow entry for `{}` needs a reason",
            entry.element
        );
    }
    Ok(config)
}

impl Config {
    pub fn apply(self, findings: &mut Vec<Finding>) -> Vec<Accepted> {
        self.allow
            .into_iter()
            .map(|entry| {
                let before = findings.len();
                findings.retain(|f| f.rule != entry.rule || !f.element.contains(&entry.element));
                Accepted {
                    rule: entry.rule,
                    element: entry.element,
                    reason: entry.reason,
                    count: before - findings.len(),
                }
            })
            .collect()
    }
}
