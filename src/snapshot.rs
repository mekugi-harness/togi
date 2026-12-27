//! Runs the build's own JavaScript in Bun with happy-dom and collects the DOM
//! of every story or route.

use crate::CheckArgs;
use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const RUNTIME: &str = include_str!("../runtime/dist/snapshot.js");
/// Bun starts and loads the bundle once per worker, so avoid tiny batches.
const BATCH: usize = 12;
/// Each worker holds a whole app in memory, so leave room on small machines.
const MAX_WORKERS: usize = 10;

#[derive(Clone, Deserialize)]
pub struct Sheet {
    href: Option<String>,
    text: String,
}

#[derive(Clone, Deserialize)]
pub struct State {
    pub id: String,
    pub source: String,
    pub status: String,
    pub note: String,
    pub html: String,
    pub width: u32,
    css: Vec<Sheet>,
}

impl State {
    pub fn document(&self) -> String {
        let mut head = String::new();
        for sheet in &self.css {
            match &sheet.href {
                Some(href) => head.push_str(&format!("<link rel=\"stylesheet\" href=\"{href}\">")),
                None => head.push_str(&format!("<style>{}</style>", sheet.text)),
            }
        }
        // Transitions would otherwise freeze on their first frame.
        head.push_str("<style>*,*::before,*::after{transition:none!important;animation-duration:0s!important;animation-delay:0s!important;animation-fill-mode:both!important}</style>");
        format!(
            "<!doctype html>{}",
            self.html.replacen("<head>", &format!("<head>{head}"), 1)
        )
    }
}

/// Reads the documents written by an earlier `--dump`, to try rule changes
/// without running the build's JavaScript again.
pub fn replay(dir: &Path) -> Result<Vec<State>> {
    let mut states = vec![];
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let Some((id, width)) = name.rsplit_once('@') else {
            continue;
        };
        if path.extension().is_some_and(|e| e == "html") {
            states.push(State {
                id: id.into(),
                source: String::new(),
                status: "rendered".into(),
                note: String::new(),
                html: std::fs::read_to_string(&path)?,
                width: width.parse()?,
                css: vec![],
            });
        }
    }
    Ok(states)
}

pub fn take(root: &Path, args: &CheckArgs, dark: bool) -> Result<Vec<State>> {
    let storybook = root.join("index.json").is_file() && root.join("iframe.html").is_file();
    if !storybook && !root.join("index.html").is_file() {
        bail!(
            "{} has neither a Storybook nor an index.html",
            root.display()
        );
    }
    let wanted = |id: &str| args.filter.as_deref().is_none_or(|text| id.contains(text));
    let batches: Vec<Vec<serde_json::Value>> = if storybook {
        let index: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("index.json"))?)?;
        let entries = index["entries"]
            .as_object()
            .context("index.json has no entries")?;
        let stories: Vec<serde_json::Value> = entries
            .values()
            .filter(|entry| entry["type"] == "story" && entry["id"].as_str().is_some_and(wanted))
            .cloned()
            .collect();
        stories.chunks(BATCH).map(<[_]>::to_vec).collect()
    } else {
        args.routes
            .iter()
            .filter(|route| wanted(route))
            .map(|route| vec![serde_json::json!({ "id": route, "title": "", "name": route })])
            .collect()
    };
    let script = std::env::temp_dir().join(format!("togi-{}.js", std::process::id()));
    std::fs::write(&script, RUNTIME)?;
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let workers = args
        .workers
        .unwrap_or(cores.saturating_sub(2).clamp(1, MAX_WORKERS));
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .build()?;
    let render = |batches: &[Vec<serde_json::Value>]| -> Result<Vec<State>> {
        let results: Vec<Result<Vec<State>>> = pool.install(|| {
        batches
            .par_iter()
            .map(|entries| {
                let job = serde_json::json!({
                    "root": root, "mode": if storybook { "storybook" } else { "app" }, "entries": entries,
                    "widths": args.widths, "height": args.height, "dark": dark, "timeoutMs": 5000,
                });
                run_batch(&script, &job.to_string())
            })
            .collect()
        });
        Ok(results.into_iter().collect::<Result<Vec<_>>>()?.concat())
    };
    let mut states = render(&batches)?;
    // A story can stall on what the stories before it left behind, so give each
    // one that timed out a worker of its own.
    let late = |state: &State| state.status == "timeout";
    let again: HashSet<String> = states
        .iter()
        .filter(|s| late(s))
        .map(|s| s.id.clone())
        .collect();
    if storybook && !again.is_empty() {
        let alone: Vec<Vec<serde_json::Value>> = batches
            .into_iter()
            .flatten()
            .filter(|entry| entry["id"].as_str().is_some_and(|id| again.contains(id)))
            .map(|entry| vec![entry])
            .collect();
        states.retain(|state| !late(state));
        states.extend(render(&alone)?);
    }
    let _ = std::fs::remove_file(&script);
    Ok(states)
}

fn run_batch(script: &Path, job: &str) -> Result<Vec<State>> {
    let mut child = Command::new("bun")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .context("cannot start bun; install it from https://bun.sh")?;
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(job.as_bytes())?;
    let output = child.wait_with_output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .map(|line| serde_json::from_str(line).context("unreadable snapshot"))
        .collect()
}
