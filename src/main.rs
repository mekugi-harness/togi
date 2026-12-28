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
use std::collections::{BTreeMap, HashSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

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
    /// Parallel snapshots or layouts. Defaults to half the cores, at most 3.
    #[arg(long)]
    workers: Option<NonZeroUsize>,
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
#[derive(serde::Serialize)]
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
        Command::Check(args) => {
            // Each Bun worker loads a whole application. Layout is CPU-heavy
            // too, so keep both phases in the same pool on shared machines.
            let workers = args.workers.map_or_else(
                || std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2).min(3)),
                NonZeroUsize::get,
            );
            rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                .build()?
                .install(|| check(&args))
        }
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
    let mut coverage = report::Coverage::default();
    let states = match &args.replay {
        Some(dir) => snapshot::replay(dir)?,
        None => snapshot::take(&root, args, dark)?,
    };
    if states.is_empty() {
        bail!("nothing to render in {}", root.display());
    }
    coverage.add(&states);
    let checker = Checker {
        height: args.height,
        dump: args.dump.as_deref(),
        root: &root,
        dark,
        only: &only,
        fonts: blitz_dom::FontContext::default(),
    };
    // Stories of one component sit together, so a chunk shares what it has
    // already focused. Merging in order keeps every run's report the same.
    let checked: Vec<Checked> = states
        .par_chunks(12)
        .flat_map_iter(|chunk| {
            let checker = &checker;
            let mut focused = HashSet::new();
            chunk
                .iter()
                .filter(|state| !state.html.is_empty())
                .map(move |state| checker.state(state, &mut focused))
        })
        .collect();
    let mut findings = merge(checked, &mut coverage);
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
    Ok(if args.report_only {
        ExitCode::SUCCESS
    } else if !findings.is_empty() {
        ExitCode::from(1)
    } else if !coverage.failed.is_empty() {
        // Nothing found, but not everything was looked at.
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    })
}

fn merge(checked: Vec<Checked>, coverage: &mut report::Coverage) -> Vec<Finding> {
    let mut merged: BTreeMap<Key, Finding> = BTreeMap::new();
    // Findings from states that could not prove the component repeats.
    let mut maybe: BTreeMap<Key, Finding> = BTreeMap::new();
    let mut repeated: HashSet<String> = HashSet::new();
    for state in checked {
        coverage.blank.extend(state.blank);
        repeated.extend(state.repeated);
        for (rule, unsure, finding) in state.findings {
            let target = if unsure { &mut maybe } else { &mut merged };
            add(target, (rule, finding.element.clone()), finding);
        }
    }
    for (key, finding) in maybe {
        if repeated.contains(&key.1) {
            add(&mut merged, key, finding);
        }
    }
    merged.into_values().collect()
}

fn add(target: &mut BTreeMap<Key, Finding>, key: Key, finding: Finding) {
    target
        .entry(key)
        .and_modify(|seen| seen.count += finding.count)
        .or_insert(finding);
}

struct Checker<'a> {
    height: u32,
    dump: Option<&'a Path>,
    root: &'a Path,
    dark: bool,
    only: &'a [Rule],
    fonts: blitz_dom::FontContext,
}

/// What one state contributes to the report.
#[derive(Default)]
struct Checked {
    blank: Option<String>,
    repeated: Vec<String>,
    /// Rule, whether it needs proof that the component repeats, and finding.
    findings: Vec<(Rule, bool, Finding)>,
}

impl Checker<'_> {
    fn state(&self, state: &snapshot::State, focused: &mut HashSet<String>) -> Checked {
        let (width, height) = (state.width, self.height);
        let document = state.document();
        let render = |height| {
            layout::render(
                &document,
                self.root,
                (width, height),
                self.dark,
                &self.fonts,
            )
        };
        let mut view = render(height);
        if let Some(dir) = self.dump {
            report::dump(dir, state, &document, &view.page);
        }
        if view.page.is_blank() {
            return Checked {
                blank: Some(format!("{} @{width}px", state.id)),
                ..Checked::default()
            };
        }
        let wanted = |rule: Rule| self.only.is_empty() || self.only.contains(&rule);
        let contrast = wanted(Rule::TextContrast);
        if contrast || wanted(Rule::EmptyBox) {
            view.resolve_paint(contrast);
        }
        let mut hits = rules::check(&view.page, wanted);
        // Overflow that a taller window absorbs comes from a fixed-height
        // frame, such as a story decorator, not from how the page is built.
        if wanted(Rule::PageScroll)
            && let Some(hit) = rules::page_scroll(&view.page)
            && rules::page_scroll(&render(height + 200).page)
                .is_some_and(|other| other.el == hit.el)
        {
            hits.push(hit);
        }
        if wanted(Rule::FocusBorder) {
            hits.extend(focus_borders(&mut view, focused));
        }
        let page = &view.page;
        let findings = hits.into_iter().map(|hit| {
            let el = &page.els[hit.el];
            let finding = Finding {
                rule: hit.rule.id().into(),
                element: el.name(),
                class: el.class.clone(),
                message: hit.message,
                source: None,
                story_file: state.source.clone(),
                count: 1,
                state: state.id.clone(),
                width,
                rect: [el.rect.x, el.rect.y, el.rect.w, el.rect.h].map(|v| v.round() as i64),
                text: nearby_text(page, hit.el),
                index: page.els[..hit.el]
                    .iter()
                    .filter(|el| el.tag != "::pseudo")
                    .count(),
            };
            (hit.rule, hit.if_repeated, finding)
        });
        Checked {
            blank: None,
            repeated: if wanted(Rule::StrayDivider) {
                rules::repeated_items(page)
            } else {
                vec![]
            },
            findings: findings.collect(),
        }
    }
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
    const LENGTH: usize = 80;
    let (mut stack, mut text) = (vec![id], String::new());
    while let Some(at) = stack.pop() {
        let el = &page.els[at];
        if !el.text.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&el.text);
            if text.len() >= LENGTH * 4 {
                break;
            }
        }
        stack.extend(el.children.iter().rev());
    }
    text.chars().take(LENGTH).collect()
}

/// Gives each distinct focusable component focus and compares the paint around
/// it and its closest wrappers. `seen` skips those already checked in the same
/// wrappers at the same width.
fn focus_borders(view: &mut layout::Rendered, seen: &mut HashSet<String>) -> Vec<Hit> {
    const WRAPPERS: usize = 4;
    let mut hits = vec![];
    let page = &view.page;
    let ids: Vec<_> = (0..page.els.len())
        .filter(|id| page.els[*id].focusable && page.els[*id].shown())
        .filter(|id| {
            let wrappers = page.ancestors(*id).take(WRAPPERS);
            let names: Vec<String> = std::iter::once(*id)
                .chain(wrappers)
                .map(|el| page.els[el].name())
                .collect();
            seen.insert(format!("{} {}", page.viewport.w, names.join(" < ")))
        })
        .collect();
    if ids.is_empty() {
        return hits;
    }
    // All controls share the same unfocused page. Save their frames
    // before moving focus so we only restyle once per target.
    view.prepare_keyboard_focus();
    let targets: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let before: Vec<_> = view.frames(id, WRAPPERS).map(|(_, frame)| frame).collect();
            (id, before)
        })
        .collect();
    for (id, before) in targets {
        view.focus(id);
        for ((el, after), before) in view.frames(id, WRAPPERS).zip(before) {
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
