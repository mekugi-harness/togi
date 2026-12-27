mod allow;
#[cfg(test)]
mod fixtures;
mod layout;
mod model;
mod report;
mod rules;
mod snapshot;
mod source;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use rayon::prelude::*;
use rules::{Hit, Rule};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Mutex;

/// Finds visual defects in a built web UI without opening a browser.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render every story or page of a build and report visual defects.
    Check(Box<CheckArgs>),
    /// List the rules.
    Rules,
}

#[derive(clap::Args)]
pub struct CheckArgs {
    /// Built Storybook (`storybook-static`) or app (`dist`) directory.
    build: PathBuf,
    /// Source tree used to turn class names into file and line.
    #[arg(long)]
    source: Option<PathBuf>,
    /// Viewport widths to lay out, in CSS pixels.
    #[arg(long, value_delimiter = ',', default_value = "1280,390")]
    widths: Vec<u32>,
    #[arg(long, default_value_t = 800)]
    height: u32,
    /// JavaScript workers; defaults to the core count less two, at most 10.
    #[arg(long)]
    workers: Option<usize>,
    /// Colour scheme reported to the page.
    #[arg(long, default_value = "dark", value_parser = ["dark", "light"])]
    scheme: String,
    /// Routes to render when the build is an app rather than a Storybook.
    #[arg(long, value_delimiter = ',', default_value = "/")]
    routes: Vec<String>,
    /// Only stories whose id contains this text.
    #[arg(long)]
    filter: Option<String>,
    /// Report only these rules.
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// Accepted findings with reasons; defaults to togi.toml when it exists.
    #[arg(long)]
    config: Option<PathBuf>,
    #[arg(long, default_value = "text", value_parser = ["text", "json"])]
    format: String,
    /// Exit 0 even when defects are found.
    #[arg(long)]
    report_only: bool,
    /// Write each laid-out box model as JSON, for checking layout accuracy.
    #[arg(long, hide = true)]
    dump: Option<PathBuf>,
    /// Check the documents in an earlier dump instead of running the build.
    #[arg(long, hide = true)]
    replay: Option<PathBuf>,
}

/// One defect, merged across every state and width that shows it.
#[derive(serde::Serialize, Clone)]
pub struct Finding {
    pub rule: String,
    pub element: String,
    pub class: String,
    pub message: String,
    pub source: Option<String>,
    pub story_file: String,
    pub count: usize,
    /// First place it was seen: state id, viewport width and box.
    pub state: String,
    pub width: u32,
    pub rect: [i64; 4],
    pub text: String,
    /// Position among the document's elements, for finding it in a browser.
    pub index: usize,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("togi: {error:#}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<ExitCode> {
    match Cli::parse().command {
        Command::Rules => {
            for rule in rules::RULES {
                println!("{}", rule.id());
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Check(args) => check(&args),
    }
}

type Key = (Rule, String);

fn check(args: &CheckArgs) -> Result<ExitCode> {
    let root = args
        .build
        .canonicalize()
        .with_context(|| format!("no build at {}", args.build.display()))?;
    let only: Vec<Rule> = args
        .only
        .iter()
        .map(|id| Rule::from_id(id).with_context(|| format!("unknown rule {id}")))
        .collect::<Result<_>>()?;
    let dark = args.scheme == "dark";
    let fonts = blitz_dom::FontContext::default();
    let merged: Mutex<BTreeMap<Key, Finding>> = Mutex::default();
    let focus_seen: Mutex<HashSet<String>> = Mutex::default();
    // Findings from states that could not prove the component repeats.
    let maybe: Mutex<BTreeMap<Key, Finding>> = Mutex::default();
    let repeated: Mutex<HashSet<String>> = Mutex::default();
    let mut coverage = report::Coverage::default();
    let states = match &args.replay {
        Some(dir) => snapshot::replay(dir)?,
        None => snapshot::take(&root, args, dark)?,
    };
    if states.is_empty() {
        bail!("nothing to render in {}", root.display());
    }
    coverage.add(&states);
    let blank: Mutex<Vec<String>> = Mutex::default();
    let trace = std::env::var_os("TOGI_DEBUG").is_some();
    states
        .par_iter()
        .filter(|state| !state.html.is_empty())
        .for_each(|state| {
            let width = state.width;
            let start = std::time::Instant::now();
            let mut view =
                layout::render(&state.document(), &root, (width, args.height), dark, &fonts);
            if let Some(dir) = &args.dump {
                report::dump(dir, state, width, &view.page);
            }
            if view.page.is_blank() {
                blank
                    .lock()
                    .unwrap()
                    .push(format!("{} @{width}px", state.id));
                return;
            }
            let mut hits = rules::check(&view.page);
            // Overflow that a taller window absorbs comes from a fixed-height
            // frame, such as a story decorator, not from how the page is built.
            if hits.iter().any(|hit| hit.rule == Rule::PageScroll) {
                let size = (width, args.height + 200);
                let taller = layout::render(&state.document(), &root, size, dark, &fonts).page;
                let still = rules::check(&taller);
                hits.retain(|hit| {
                    hit.rule != Rule::PageScroll
                        || still
                            .iter()
                            .any(|other| other.rule == Rule::PageScroll && other.el == hit.el)
                });
            }
            let laid_out = start.elapsed();
            hits.extend(focus_borders(&mut view, &focus_seen));
            if trace {
                eprintln!(
                    "{} {} elements, layout {laid_out:?}, focus {:?}",
                    state.id,
                    view.page.els.len(),
                    start.elapsed() - laid_out
                );
            }
            repeated
                .lock()
                .unwrap()
                .extend(rules::repeated_items(&view.page));
            for hit in hits {
                if !only.is_empty() && !only.contains(&hit.rule) {
                    continue;
                }
                let el = &view.page.els[hit.el];
                let key = (hit.rule, el.name());
                let mut target = if hit.if_repeated { &maybe } else { &merged }
                    .lock()
                    .unwrap();
                target
                    .entry(key)
                    .and_modify(|f| f.count += 1)
                    .or_insert_with(|| Finding {
                        rule: hit.rule.id().into(),
                        element: el.name(),
                        class: el.class.clone(),
                        message: hit.message,
                        source: None,
                        story_file: state.source.clone(),
                        count: 1,
                        state: state.id.clone(),
                        width,
                        rect: [el.rect.x, el.rect.y, el.rect.w, el.rect.h]
                            .map(|v| v.round() as i64),
                        text: nearby_text(&view.page, hit.el),
                        index: view.page.els[..hit.el]
                            .iter()
                            .filter(|el| el.tag != "::pseudo")
                            .count(),
                    });
            }
        });
    coverage.blank = blank.into_inner().unwrap();
    coverage.blank.sort();
    let mut merged = merged.into_inner().unwrap();
    let repeated = repeated.into_inner().unwrap();
    for (key, finding) in maybe.into_inner().unwrap() {
        if repeated.contains(&key.1) {
            merged
                .entry(key)
                .and_modify(|f| f.count += finding.count)
                .or_insert(finding);
        }
    }
    let mut findings: Vec<Finding> = merged.into_values().collect();
    let accepted = allow::load(args.config.as_deref())?.apply(&mut findings);
    if let Some(source) = &args.source {
        let index = source::Index::build(source);
        for finding in &mut findings {
            finding.source = index.locate(&finding.class);
        }
        let all = findings.len();
        findings.retain(|finding| !index.only_in_stories(&finding.class));
        coverage.story_markup = all - findings.len();
        findings = by_source(findings);
    }
    report::print(args, &findings, &coverage, &accepted)?;
    Ok(if findings.is_empty() || args.report_only {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// Variants of one component come from one line, so they are one fix.
fn by_source(findings: Vec<Finding>) -> Vec<Finding> {
    let mut out: Vec<Finding> = vec![];
    for finding in findings {
        let same = out.iter_mut().find(|seen| {
            seen.source.is_some() && seen.source == finding.source && seen.rule == finding.rule
        });
        match same {
            Some(seen) => seen.count += finding.count,
            None => out.push(finding),
        }
    }
    out
}

fn nearby_text(page: &model::Page, id: usize) -> String {
    let (mut stack, mut words) = (vec![id], vec![]);
    while let Some(at) = stack.pop() {
        let el = &page.els[at];
        if !el.text.is_empty() {
            words.push(el.text.clone());
        }
        stack.extend(el.children.iter().rev());
    }
    words.join(" ").chars().take(80).collect()
}

/// Gives each distinct focusable component focus and compares the paint around
/// it and its closest wrappers.
fn focus_borders(view: &mut layout::Rendered, seen: &Mutex<HashSet<String>>) -> Vec<Hit> {
    const WRAPPERS: usize = 4;
    let mut hits = vec![];
    let mut names: HashMap<String, usize> = HashMap::new();
    for (id, el) in view.page.els.iter().enumerate() {
        if el.focusable && el.shown() {
            names.entry(el.name()).or_insert(id);
        }
    }
    let mut targets: Vec<usize> = {
        let mut seen = seen.lock().unwrap();
        names
            .into_iter()
            .filter(|(name, _)| seen.insert(name.clone()))
            .map(|(_, id)| id)
            .collect()
    };
    targets.sort_unstable();
    for id in targets {
        let before = view.unfocused(id, WRAPPERS);
        for ((el, after), before) in view.focused(id, WRAPPERS).into_iter().zip(before) {
            let changed = |after: Option<String>, before: Option<String>| {
                after.filter(|value| Some(value) != before.as_ref())
            };
            let drawn = changed(after.outline, before.outline)
                .map(|line| format!("outline {line}"))
                .or_else(|| changed(after.shadow, before.shadow).map(|s| format!("ring {s}")))
                .or_else(|| changed(after.border, before.border).map(|c| format!("border {c}")));
            let Some(drawn) = drawn else { continue };
            let whose = if el == id {
                String::new()
            } else {
                format!(" when `{}` inside it", view.page.els[id].name())
            };
            hits.push(Hit::new(
                Rule::FocusBorder,
                el,
                format!("focus{whose} draws {drawn}"),
            ));
            break;
        }
    }
    hits
}
