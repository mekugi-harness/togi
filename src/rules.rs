//! Rules over the box model. Each one reports the element that would change in
//! a fix, plus the measurement that triggered it.

mod bounds;
mod contrast;
mod peers;

use crate::model::{El, Page, Rect, Side};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rule {
    FocusBorder,
    StrayDivider,
    DoubleDivider,
    NestedBorder,
    BorderStack,
    TextContrast,
    BorderBox,
    InsetMismatch,
    StackedPadding,
    UnevenPadding,
    UnnamedAction,
    EmptyBox,
    TextSpill,
    BrokenWrap,
    TextOverlap,
    RowOutlier,
    BoxSpill,
    PeerSize,
    CrowdedActions,
    RowAlignment,
    WrappedAction,
    PageScroll,
}

pub const RULES: [Rule; 22] = [
    Rule::FocusBorder,
    Rule::StrayDivider,
    Rule::DoubleDivider,
    Rule::NestedBorder,
    Rule::BorderStack,
    Rule::TextContrast,
    Rule::BorderBox,
    Rule::InsetMismatch,
    Rule::StackedPadding,
    Rule::UnevenPadding,
    Rule::UnnamedAction,
    Rule::EmptyBox,
    Rule::TextSpill,
    Rule::BrokenWrap,
    Rule::TextOverlap,
    Rule::RowOutlier,
    Rule::BoxSpill,
    Rule::PeerSize,
    Rule::CrowdedActions,
    Rule::RowAlignment,
    Rule::WrappedAction,
    Rule::PageScroll,
];

impl Rule {
    pub fn id(self) -> &'static str {
        match self {
            Rule::FocusBorder => "focus-border",
            Rule::StrayDivider => "stray-divider",
            Rule::DoubleDivider => "double-divider",
            Rule::NestedBorder => "nested-border",
            Rule::BorderStack => "border-stack",
            Rule::TextContrast => "text-contrast",
            Rule::BorderBox => "border-box",
            Rule::InsetMismatch => "inset-mismatch",
            Rule::StackedPadding => "stacked-padding",
            Rule::UnevenPadding => "uneven-padding",
            Rule::UnnamedAction => "unnamed-action",
            Rule::EmptyBox => "empty-box",
            Rule::TextSpill => "text-spill",
            Rule::BrokenWrap => "broken-wrap",
            Rule::TextOverlap => "text-overlap",
            Rule::RowOutlier => "row-outlier",
            Rule::BoxSpill => "box-spill",
            Rule::PeerSize => "peer-size",
            Rule::CrowdedActions => "crowded-actions",
            Rule::RowAlignment => "row-alignment",
            Rule::WrappedAction => "wrapped-action",
            Rule::PageScroll => "page-scroll",
        }
    }
    pub fn from_id(id: &str) -> Option<Rule> {
        RULES.into_iter().find(|rule| rule.id() == id)
    }
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub rule: Rule,
    pub el: usize,
    pub message: String,
    /// Set when this state alone cannot tell; the hit counts only if another
    /// state shows the component repeating as a list item.
    pub if_repeated: bool,
}

impl Hit {
    pub fn new(rule: Rule, el: usize, message: String) -> Hit {
        Hit {
            rule,
            el,
            message,
            if_repeated: false,
        }
    }
}

pub fn check(page: &Page, wanted: impl Fn(Rule) -> bool) -> Vec<Hit> {
    // Some rules share a decision, e.g. a nested border takes precedence
    // over a border stack even when only the latter is requested.
    let dividers = wanted(Rule::StrayDivider);
    let contrast = wanted(Rule::TextContrast);
    let insets = wanted(Rule::InsetMismatch);
    let names = wanted(Rule::UnnamedAction);
    let empty = wanted(Rule::EmptyBox);
    let bounds = wanted(Rule::BoxSpill);
    let rows = wanted(Rule::RowOutlier);
    let peers = wanted(Rule::PeerSize);
    let crowded = wanted(Rule::CrowdedActions);
    let aligned = wanted(Rule::RowAlignment);
    let wrapped = wanted(Rule::WrappedAction);
    let borders = [Rule::NestedBorder, Rule::BorderStack, Rule::BorderBox]
        .into_iter()
        .any(&wanted);
    let spacing = wanted(Rule::StackedPadding) || wanted(Rule::UnevenPadding);
    let text = wanted(Rule::TextSpill) || wanted(Rule::BrokenWrap);
    let mut hits = vec![];
    // An escaping box explains the labels it carries out with it. Find
    // these boundaries first, including inline boxes in a parent's line.
    if bounds {
        for (id, el) in page.els.iter().enumerate() {
            if el.shown() && !matches!(el.tag.as_str(), "html" | "body") {
                bounds::check(page, id, &mut hits);
            }
        }
    }
    let spills: HashSet<_> = hits.iter().map(|hit| hit.el).collect();
    for id in 0..page.els.len() {
        let el = &page.els[id];
        if el.tag == "html" || el.tag == "body" || !el.style.visible {
            continue;
        }
        // A squeezed label can have text layout but no visible box.
        if text && el.rect.h > 2.0 {
            text_fit(page, id, &spills, &mut hits);
        }
        if !el.shown() {
            continue;
        }
        if dividers {
            stray_divider(page, id, &mut hits);
        }
        if contrast {
            contrast::check(page, id, &mut hits);
        }
        if borders {
            border_box(page, id, &mut hits);
        }
        if insets {
            inset_mismatch(page, id, &mut hits);
        }
        if spacing {
            padding(page, id, &mut hits);
        }
        if names {
            unnamed_action(page, id, &mut hits);
        }
        if empty {
            empty_box(page, id, &mut hits);
        }
        if rows {
            row_outlier(page, id, &mut hits);
        }
        if crowded {
            hits.extend(peers::crowded(page, id));
        }
        if aligned || wrapped {
            hits.extend(peers::row(page, id, aligned, wrapped));
        }
        if peers {
            hits.extend(peers::check(page, id));
        }
    }
    hits.retain(|hit| wanted(hit.rule));
    if wanted(Rule::DoubleDivider) {
        double_divider(page, &mut hits);
    }
    if wanted(Rule::TextOverlap) {
        text_overlap(page, &mut hits);
    }
    hits
}

fn round(value: f64) -> i64 {
    value.round() as i64
}

/// A line drawn by one horizontal border, as opposed to a box outline.
fn rule_line(el: &El) -> Option<Side> {
    let (top, bottom) = (el.border_shown(Side::Top), el.border_shown(Side::Bottom));
    if el.border_shown(Side::Left) || el.border_shown(Side::Right) || top == bottom {
        return None;
    }
    Some(if top { Side::Top } else { Side::Bottom })
}

/// Names of components that repeat as divided list items in this state.
pub fn repeated_items(page: &Page) -> Vec<String> {
    (0..page.els.len())
        .filter(|id| page.els[*id].shown() && rule_line(&page.els[*id]).is_some())
        .filter(|id| page.siblings(*id).any(|s| s != *id && page.alike(s, *id)))
        .map(|id| page.els[id].name())
        .collect()
}

/// A list-item divider that lands where there is no neighbouring item.
fn stray_divider(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    let el = &page.els[id];
    if matches!(
        el.tag.as_str(),
        "td" | "th" | "tr" | "thead" | "tbody" | "tfoot" | "hr"
    ) {
        return;
    }
    let Some(side) = rule_line(el) else { return };
    if el.parent.is_none() || !el.paints_in_flow() {
        return;
    }
    let neighbour = page.neighbour(id, side);
    // A rule under a heading or header is a deliberate section rule.
    let titled = |n: usize| {
        let el = &page.els[n];
        el.tag == "header"
            || el.tag == "legend"
            || is_heading(el)
            || page
                .only_flow_child(n)
                .is_some_and(|only| is_heading(&page.els[only]))
    };
    // Items of one list need not share a shape to be separated by a line.
    let same_list = |n: usize| el.tag == "li" && page.els[n].tag == "li";
    if neighbour
        .is_some_and(|n| page.alike(n, id) || same_list(n) || side == Side::Top && titled(n))
    {
        return;
    }
    let place = match (side, neighbour) {
        (Side::Top, None) => "above the first item, with nothing to separate it from".into(),
        (Side::Top, Some(n)) => format!(
            "between the first item and an unrelated `{}`",
            page.els[n].name()
        ),
        // A closing line at the end of a list is a common, harmless convention.
        (_, None) => return,
        (_, Some(n)) => format!(
            "between the last item and an unrelated `{}`",
            page.els[n].name()
        ),
    };
    let mut hit = Hit::new(
        Rule::StrayDivider,
        id,
        format!("item divider drawn {place}"),
    );
    hit.if_repeated = !page
        .siblings(id)
        .any(|s| s != id && page.alike(s, id) && rule_line(&page.els[s]) == Some(side));
    hits.push(hit);
}

fn is_heading(el: &El) -> bool {
    matches!(el.tag.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6") || el.role == "heading"
}

/// Two parallel lines with nothing between them.
fn double_divider(page: &Page, hits: &mut Vec<Hit>) {
    let mut lines: Vec<(usize, Rect)> = vec![];
    for (id, el) in page.els.iter().enumerate() {
        if !el.shown()
            || el.rect.w < 80.0
            || el.is_control()
            || matches!(el.tag.as_str(), "td" | "th")
        {
            continue;
        }
        for side in [Side::Top, Side::Bottom] {
            if el.border_shown(side) {
                let y = if side == Side::Top {
                    el.rect.y
                } else {
                    el.rect.bottom() - 1.0
                };
                lines.push((
                    id,
                    Rect {
                        y,
                        h: 1.0,
                        ..el.rect
                    },
                ));
            }
        }
        if el.rect.h <= 2.0 && el.fill_shown() {
            lines.push((id, el.rect));
        }
    }
    lines.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
    for pair in lines.windows(2) {
        let [(a, upper), (b, lower)] = pair else {
            continue;
        };
        let gap = lower.y - upper.y;
        let overlap = upper.right().min(lower.right()) - upper.x.max(lower.x);
        // Two boxes stacked with a gap are separate cards, not a doubled line.
        let boxes = page.els[*a].border_sides() >= 3 && page.els[*b].border_sides() >= 3;
        // Content scrolling under a pinned bar, or past the edge of a scrolling
        // pane, meets that border by chance.
        let layers = page.layer(*a) != page.layer(*b) || page.pane(*a) != page.pane(*b);
        if a == b
            || boxes
            || layers
            || !(0.5..=8.0).contains(&gap)
            || overlap < 0.8 * upper.w.max(lower.w)
        {
            continue;
        }
        let between = Rect {
            x: upper.x,
            y: upper.y + 1.0,
            w: upper.w,
            h: gap - 1.0,
        };
        let filled = page.els.iter().any(|el| {
            el.text_rect
                .or(el.is_replaced().then_some(el.rect))
                .is_some_and(|r| r.intersect(between).is_some())
        });
        if !filled {
            let target = if rule_line(&page.els[*b]).is_some() {
                *b
            } else {
                *a
            };
            let other = if target == *b { *a } else { *b };
            hits.push(Hit::new(
                Rule::DoubleDivider,
                target,
                format!(
                    "second line {}px from the one on `{}`",
                    round(gap),
                    page.els[other].name()
                ),
            ));
        }
    }
}

fn border_box(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    let el = &page.els[id];
    if el.border_sides() < 3 || !is_container(page, id) || marks_selection(page, id) {
        return;
    }
    let outer = page.ancestors(id).find(|a| {
        let outer = &page.els[*a];
        outer.border_sides() >= 3 && !outer.is_control()
    });
    if let Some(outer) = outer {
        let gap = |side: Side| (page.els[outer].rect.edge(side) - el.rect.edge(side)).abs();
        if gap(Side::Left) <= 32.0 && gap(Side::Right) <= 32.0 {
            hits.push(Hit::new(
                Rule::NestedBorder,
                id,
                format!(
                    "bordered box {}px inside bordered `{}`",
                    round(gap(Side::Left)),
                    page.els[outer].name()
                ),
            ));
            return;
        }
    }
    let mut with = vec![];
    if el.fill_shown() {
        with.push("its own background");
    }
    if el.style.shadow {
        with.push("a shadow");
    }
    let (rule, message) = if with.is_empty() {
        (
            Rule::BorderBox,
            "container separated by a border alone; use elevation or spacing".into(),
        )
    } else {
        (
            Rule::BorderStack,
            format!("border stacked with {}; keep one", with.join(" and ")),
        )
    };
    hits.push(Hit::new(rule, id, message));
}

/// An accent outline that a same-sized neighbour lacks says which one is chosen.
fn marks_selection(page: &Page, id: usize) -> bool {
    let el = &page.els[id];
    let line = |el: &El| el.style.ring.unwrap_or(el.style.border_color[0]);
    let [r, g, b, _] = line(el).0;
    let vivid = r.max(g).max(b) - r.min(g).min(b) > 0.25;
    vivid
        && page.siblings(id).any(|s| {
            let other = &page.els[s];
            other.tag == el.tag
                && (other.rect.w - el.rect.w).abs() <= 1.0
                && line(other).distance(line(el)) > 30.0
                && is_container(page, s)
        })
}

/// A box that groups content, rather than a control, badge, field or swatch.
fn is_container(page: &Page, id: usize) -> bool {
    let el = &page.els[id];
    if el.is_control() || el.is_replaced() || el.rect.w < 96.0 || el.rect.h < 40.0 {
        return false;
    }
    // A chip inside running text, such as inline code, is not a container.
    if el.style.display == "inline" {
        return false;
    }
    if matches!(el.tag.as_str(), "kbd" | "td" | "th" | "table" | "::pseudo") {
        return false;
    }
    if page.ancestors(id).any(|a| page.els[a].is_control()) {
        return false;
    }
    // A bordered wrapper around a text field is the field's own chrome.
    let mut stack = el.children.clone();
    let mut area = 0.0;
    while let Some(child) = stack.pop() {
        let inner = &page.els[child];
        if matches!(inner.tag.as_str(), "input" | "textarea" | "select") || inner.editable {
            area += inner.rect.w * inner.rect.h;
        }
        stack.extend(&inner.children);
    }
    area < 0.35 * el.rect.w * el.rect.h
}

/// Follows the elements that sit on one edge down to the first visible paint,
/// adding up the padding and margin passed on the way.
struct EdgeChain {
    space: f64,
    /// Elements that contribute space on this edge.
    contributors: Vec<usize>,
    end: usize,
    interactive: bool,
    indented: bool,
}

fn edge_chain(page: &Page, id: usize, side: Side) -> EdgeChain {
    let mut chain = EdgeChain {
        space: 0.0,
        contributors: vec![],
        end: id,
        interactive: false,
        indented: false,
    };
    let mut at = id;
    let i = side as usize;
    loop {
        let el = &page.els[at];
        chain.end = at;
        chain.interactive |= el.is_control() || el.style.cursor == "pointer";
        chain.indented |= matches!(el.tag.as_str(), "ul" | "ol" | "blockquote" | "dd" | "menu")
            || matches!(
                el.role.as_str(),
                "tree" | "group" | "list" | "menu" | "listbox"
            )
            || (at != id && el.border_shown(Side::Left));
        if at != id && el.is_surface() || el.is_replaced() {
            return chain;
        }
        if el.style.padding[i] > 0.0 {
            chain.space += el.style.padding[i];
            chain.contributors.push(at);
        }
        // A surface's own ink is its box, which says nothing about its content.
        let Some(ink) = page.content_ink(at) else {
            return chain;
        };
        let next = page.flow_children(at).find(|child| {
            page.els[*child]
                .ink
                .is_some_and(|rect| (rect.edge(side) - ink.edge(side)).abs() < 1.0)
        });
        let own = el
            .text_rect
            .is_some_and(|rect| (rect.edge(side) - ink.edge(side)).abs() < 1.0);
        match next {
            Some(next) if !own => {
                let margin = page.els[next].style.margin[i];
                if margin > 0.0 {
                    chain.space += margin;
                    chain.contributors.push(next);
                }
                at = next;
            }
            _ => return chain,
        }
    }
}

/// Left edges a neighbour could sensibly line up with.
#[derive(Default)]
struct Edges {
    /// Visible paint: surfaces and the content inside them.
    painted: Vec<f64>,
    /// Edges that explain an alignment but are no evidence of a mismatch: the
    /// hit area of an unpainted control, a barely visible fill, or the label after a leading icon.
    implied: Vec<f64>,
}

fn left_edges(page: &Page, id: usize) -> Edges {
    let mut edges = Edges::default();
    let mut at = id;
    loop {
        let el = &page.els[at];
        let Some(ink) = el.ink else { return edges };
        if el.is_surface() {
            edges.painted.push(el.rect.x);
        } else if el.is_control() || el.has_fill() {
            edges.implied.push(el.rect.x);
        }
        if let Some(text) = el.text_rect {
            edges.painted.push(text.x);
        }
        let start = |id: &usize| page.els[*id].ink.map_or(f64::MAX, |r| r.x);
        let mut inner: Vec<_> = page.flow_children(at).collect();
        inner.sort_by(|a, b| start(a).total_cmp(&start(b)));
        if let [icon, label, ..] = inner.as_slice()
            && page.els[*icon].rect.w <= ICON
            && start(label) >= page.els[*icon].rect.right()
        {
            edges.implied.push(start(label));
        }
        match inner.first() {
            Some(next) => at = *next,
            None => {
                edges.painted.push(ink.x);
                return edges;
            }
        }
    }
}

/// Widest box still treated as a leading icon, dot or avatar.
const ICON: f64 = 32.0;

/// The control or badge that closes a single-line row.
fn trailing(page: &Page, row: usize) -> Option<usize> {
    let line = |id: usize| {
        let style = &page.els[id].style;
        style.display.ends_with("flex") && !style.flex_direction.starts_with("column")
    };
    let mut at = row;
    // Step through wrappers down to the box that lays the row out.
    while !line(at) {
        at = page.only_flow_child(at)?;
    }
    loop {
        let last = page.flow_children(at).next_back()?;
        let end = &page.els[last];
        if end.is_control() || end.is_surface() {
            return Some(last);
        }
        if !line(last) {
            return None;
        }
        at = last;
    }
}

/// Follow the leading edge through wrappers and optional timeline markers.
/// Return the aligned graphic, the label inset and the box setting the gap.
fn icon_label(page: &Page, mut row: usize) -> Option<(Rect, f64, usize)> {
    loop {
        let mut kids = page.flow_children(row);
        let first = kids.next()?;
        let Some(label) = kids.next() else {
            row = first;
            continue;
        };
        let leading = &page.els[first];
        if leading.rect.w > ICON {
            return None;
        }
        let graphic = std::iter::successors(Some(first), |id| page.only_flow_child(*id))
            .find(|id| matches!(page.els[*id].tag.as_str(), "svg" | "img"));
        let Some(graphic) = graphic else {
            if leading.text_rect.is_some() || page.els[label].rect.x < leading.rect.right() {
                return None;
            }
            row = label;
            continue;
        };
        let icon = page.els[graphic].rect;
        let ink = page.els[label].ink?;
        if ink.x >= icon.right() && ink.y < icon.bottom() && ink.bottom() > icon.y {
            return Some((icon, ink.x, row));
        }
        // A subgrid may wrap the label below the icon in Blitz only.
        let gap = page.els[row].style.icon_track_gap?;
        if ink.y < icon.bottom() || (leading.rect.w - icon.w).abs() > 1.0 {
            return None;
        }
        let owner = page
            .ancestors(row)
            .take_while(|id| page.els[*id].style.icon_track_gap == Some(gap))
            .last()
            .unwrap_or(row);
        return Some((icon, icon.right() + gap, owner));
    }
}

/// One block in a stack starts further in than its neighbours, only because of
/// padding nobody can see.
fn inset_mismatch(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    let parent = &page.els[id];
    if !parent.stacks_vertically() || parent.style.text_align == "center" {
        return;
    }
    let kids: Vec<_> = page.flow_children(id).collect();
    for pair in kids.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if page.els[a].rect.bottom() > page.els[b].rect.y + 1.0 || !page.alike(a, b) {
            continue;
        }
        if let (Some((left, x, first)), Some((right, y, second))) =
            (icon_label(page, a), icon_label(page, b))
            && (left.x - right.x).abs() <= 1.0
            && (left.w - right.w).abs() <= 1.0
            && (4.0..=16.0).contains(&(x - y).abs())
        {
            hits.push(Hit::new(
                Rule::InsetMismatch,
                if x > y { first } else { second },
                format!(
                    "label starts {}px further in despite aligned icons",
                    round((x - y).abs())
                ),
            ));
        }
    }
    if kids.len() < 2 || matches!(parent.tag.as_str(), "ul" | "ol" | "menu") {
        return;
    }
    let edges: Vec<Edges> = kids.iter().map(|kid| left_edges(page, *kid)).collect();
    for (i, kid) in kids.iter().enumerate() {
        let el = &page.els[*kid];
        let Some(ink) = el.ink else { continue };
        if el.is_surface() || el.has_fill() || el.is_control() || el.rect.w < 0.5 * parent.rect.w {
            continue;
        }
        let chain = edge_chain(page, *kid, Side::Left);
        if chain.interactive || chain.indented || chain.space < 4.0 {
            continue;
        }
        // Compare with vertical neighbours only; grid columns sit side by side.
        let stacked: Vec<usize> = (0..kids.len())
            .filter(|j| {
                let other = page.els[kids[*j]].rect;
                *j != i
                    && (other.bottom() <= el.rect.y + 1.0 || other.y >= el.rect.bottom() - 1.0)
                    && other.x < el.rect.right()
                    && el.rect.x < other.right()
            })
            .collect();
        let lined_up = stacked.iter().any(|j| {
            // Rows in a menu carry their own hover padding, so a label above them
            // only needs to sit close to their text.
            let row = edge_chain(page, kids[*j], Side::Left).interactive;
            let slack = if row { 4.5 } else { 1.5 };
            let all = |k: usize| edges[k].painted.iter().chain(&edges[k].implied);
            all(*j).any(|theirs| all(i).any(|ours| (theirs - ours).abs() <= slack))
        });
        if lined_up {
            continue;
        }
        // Padded content under an edge-to-edge image, bar or panel is a normal
        // card or page layout, so those neighbours are not evidence.
        let full_bleed = |j: &usize| {
            std::iter::successors(Some(kids[*j]), |at| page.only_flow_child(*at)).any(|at| {
                let other = &page.els[at];
                (other.is_surface() || other.is_replaced()) && other.rect.w >= 0.98 * parent.rect.w
            })
        };
        let nearest = stacked
            .iter()
            .filter(|j| !full_bleed(j))
            .flat_map(|j| {
                edges[*j]
                    .painted
                    .iter()
                    .map(|edge| (kids[*j], ink.x - edge))
            })
            .filter(|(_, offset)| (3.0..=32.0).contains(offset) && *offset <= chain.space + 1.5)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        // Centred content is meant to float free of the left edge.
        let centred = ((ink.x + ink.right()) - (el.rect.x + el.rect.right())).abs() < 4.0
            && (ink.w < 0.8 * (el.rect.w - 2.0 * chain.space)
                || page.els[chain.end].style.text_align == "center");
        if let (Some((other, offset)), false) = (nearest, centred) {
            let blame = chain.contributors.first().copied().unwrap_or(*kid);
            hits.push(Hit::new(
                Rule::InsetMismatch,
                blame,
                format!(
                    "content starts {}px further in than its neighbour `{}`",
                    round(offset),
                    page.els[other].name()
                ),
            ));
        }
    }
}

/// Padding problems inside a visible surface.
fn padding(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    let el = &page.els[id];
    if !el.is_surface()
        || el.is_control()
        || el.is_replaced()
        || el.rect.w < 96.0
        || el.rect.h < 32.0
    {
        return;
    }
    let [top, bottom, left] =
        [Side::Top, Side::Bottom, Side::Left].map(|side| edge_chain(page, id, side));
    let real = |chain: &EdgeChain, side: usize| {
        chain
            .contributors
            .iter()
            .filter(|c| page.els[**c].style.padding[side] >= 8.0)
            .copied()
            .collect::<Vec<_>>()
    };
    let (across, down) = (real(&left, 3), real(&top, 0));
    if across.len() >= 2
        && down.len() >= 2
        && left.space >= 24.0
        && top.space >= 24.0
        && !left.interactive
    {
        let shared = across.iter().rev().find(|c| down.contains(c) && **c != id);
        if let Some(inner) = shared {
            hits.push(Hit::new(
                Rule::StackedPadding,
                *inner,
                format!(
                    "adds padding inside already padded `{}`: {}px left, {}px top in total",
                    el.name(),
                    round(left.space),
                    round(top.space)
                ),
            ));
        }
    }
    let Some(ink) = page
        .flow_children(id)
        .filter_map(|c| page.els[c].ink)
        .reduce(Rect::union)
    else {
        return;
    };
    let (above, below) = (ink.y - el.rect.y, el.rect.bottom() - ink.bottom());
    let authored = (above - top.space).abs() <= 3.0 && (below - bottom.space).abs() <= 3.0;
    let scrolls = matches!(el.style.overflow_y.as_str(), "auto" | "scroll");
    // Content flush with one edge, such as a card's cover image, is a choice.
    let flush = above.min(below) < 4.0;
    // A header and the section under it each choose their own padding.
    let sections = down
        .iter()
        .chain(&real(&bottom, 2))
        .any(|c| *c != id && !(top.contributors.contains(c) && bottom.contributors.contains(c)));
    if authored
        && !sections
        && !scrolls
        && !flush
        && (above - below).abs() >= 8.0
        && above.max(below) >= 1.75 * above.min(below).max(1.0)
    {
        hits.push(Hit::new(
            Rule::UnevenPadding,
            id,
            format!(
                "{}px above the content but {}px below",
                round(above),
                round(below)
            ),
        ));
    }
}

/// Look for positive evidence of an icon and no plausible name. Tabs with
/// roving tabindex still need a name even when they're not in the tab order.
fn unnamed_action(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    let el = &page.els[id];
    let action = |el: &El| {
        el.tag == "button"
            || el.link
            || matches!(el.role.as_str(), "button" | "link" | "tab" | "menuitem")
    };
    if !action(el)
        || el.name_hidden
        || el.tag == "button" && page.ancestors(id).any(|at| page.els[at].tag == "label")
    {
        return;
    }
    let mut icon = false;
    let mut stack = vec![id];
    while let Some(at) = stack.pop() {
        let inner = &page.els[at];
        if inner.style.display == "none" {
            continue;
        }
        // A nested action owns its icon, not the surrounding control.
        if id != at && action(inner) {
            return;
        }
        // A decorative (aria-hidden) icon still paints, and clipped text
        // can still name the control even when it has no visible ink.
        if !inner.name_hidden
            && !inner.style.visibility_hidden
            && (inner.name_hint || !inner.text.is_empty())
        {
            return;
        }
        icon |= matches!(inner.tag.as_str(), "svg" | "img")
            && inner.shown()
            && inner.rect.w <= ICON
            && inner.rect.h <= ICON;
        stack.extend(&inner.children);
    }
    if icon {
        hits.push(Hit::new(
            Rule::UnnamedAction,
            id,
            "icon-only action has no accessible name; add aria-label or screen-reader text".into(),
        ));
    }
}

fn empty_box(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    let el = &page.els[id];
    if el.role == "img"
        && el.name_hint
        && !el.name_hidden
        && !el.is_replaced()
        && el.text.is_empty()
        && el.children.is_empty()
        && el.text_rect.is_none()
        && !el.style.animated
        && !el.style.paint_effect
        && !el.has_fill()
        && !el.style.background_image
        && !el.style.shadow
        && el.border_sides() == 0
        && (4.0..=ICON).contains(&el.rect.w)
        && (4.0..=ICON).contains(&el.rect.h)
    {
        hits.push(Hit::new(
            Rule::EmptyBox,
            id,
            format!(
                "named {}x{}px image has no visible content, fill or border",
                round(el.rect.w),
                round(el.rect.h)
            ),
        ));
        return;
    }
    if el.is_control()
        || el.is_replaced()
        || el.style.animated
        || el.style.background_image
        || !el.in_flow()
        || page.ancestors(id).any(|a| page.els[a].editable)
    {
        return;
    }
    let row =
        matches!(el.tag.as_str(), "li" | "tr") || matches!(el.role.as_str(), "listitem" | "row");
    let boxed = el.border_sides() >= 3 && el.rect.w >= 96.0 && el.rect.h >= 24.0;
    if !(boxed || row && el.rect.h >= 12.0) || !el.role.is_empty() && !row {
        return;
    }
    let mut stack = vec![id];
    while let Some(at) = stack.pop() {
        let inner = &page.els[at];
        let painted = at != id
            && inner.shown()
            && (inner.fill_shown() || inner.is_replaced() || inner.style.animated);
        if painted || inner.text_rect.is_some() || !inner.text.is_empty() {
            return;
        }
        stack.extend(&inner.children);
    }
    let kind = if boxed { "bordered box" } else { "row" };
    let size = format!("{}x{}px", round(el.rect.w), round(el.rect.h));
    hits.push(Hit::new(
        Rule::EmptyBox,
        id,
        format!("{size} {kind} with nothing in it"),
    ));
}

/// Text that leaves its box, is cut without an ellipsis, or wraps into a column.
fn text_fit(page: &Page, id: usize, spills: &HashSet<usize>, hits: &mut Vec<Hit>) {
    let el = &page.els[id];
    let Some(text) = el.text_rect else { return };
    if el.aria_hidden
        || bounds::concealed(page, id)
        || el.text.is_empty() && el.children.iter().any(|kid| spills.contains(kid))
    {
        return;
    }
    if el.rect.w <= 2.0 {
        if el.in_flow()
            && el.rect.h >= 8.0
            && !el.text.is_empty()
            && el.style.text_overflow == "ellipsis"
            && matches!(el.style.overflow_x.as_str(), "hidden" | "clip")
            && let Some(parent) = el.parent
            && (page.els[parent].style.display.ends_with("flex")
                || page.els[parent].style.display.ends_with("grid"))
            && page.flow_children(parent).any(|kid| kid != id)
        {
            hits.push(Hit::new(
                Rule::TextSpill,
                id,
                format!(
                    "label squeezed to {}px; not even an ellipsis fits",
                    round(el.rect.w)
                ),
            ));
        }
        return;
    }
    let chars = el.text.chars().count();
    if el.lines >= 4
        && chars >= 8
        && chars as f64 / el.lines as f64 <= 3.0
        && el.lines > el.text.split_whitespace().count()
        && !matches!(el.tag.as_str(), "pre" | "textarea")
    {
        hits.push(Hit::new(
            Rule::BrokenWrap,
            id,
            format!(
                "{chars} characters wrapped onto {} lines in {}px",
                el.lines,
                round(el.rect.w)
            ),
        ));
        return;
    }
    // Taffy ignores intrinsic minimum widths. They can prevent horizontal
    // overflow, but not a fixed-height box cutting off the last line.
    let mut check_y = true;
    let mut check_x = el.style.text_overflow != "ellipsis"
        && !page.ancestors(id).any(|a| page.els[a].style.grows);
    for at in std::iter::once(id).chain(page.ancestors(id)) {
        let holder = &page.els[at];
        let bounds = holder.rect;
        if bounds.w <= 2.0 || bounds.h <= 2.0 {
            return;
        }
        let style = &holder.style;
        let hides_x = matches!(style.overflow_x.as_str(), "hidden" | "clip");
        let hides_y = matches!(style.overflow_y.as_str(), "hidden" | "clip");
        check_x &= !matches!(style.overflow_x.as_str(), "auto" | "scroll")
            && !(hides_x && style.text_overflow == "ellipsis");
        // Blitz gives nested subgrids independent tracks. If the grid
        // grew past its parent, a line containing only a width-capped
        // ellipsis can appear to spill even though the label shrinks.
        if check_x
            && style.column_subgrid
            && let Some(parent) = holder.parent
            && page.els[parent].style.column_subgrid
            && bounds.w > page.els[parent].rect.w + 1.0
            && el.text.is_empty()
            && page
                .only_flow_child(id)
                .is_some_and(|child| page.els[child].style.capped_ellipsis)
        {
            check_x = false;
        }
        let horizontal = check_x && (hides_x || holder.is_surface() || holder.tag == "body");
        // Don't diagnose a fully hidden pane or intentional line clamp.
        let vertical = check_y && hides_y && !style.line_clamp && text.intersect(bounds).is_some();
        if let Some((edge, over)) = bounds::excess(text, bounds, horizontal, vertical) {
            let hidden = if matches!(edge, "left" | "right") {
                hides_x
            } else {
                hides_y
            };
            let how = if hidden { "is cut off" } else { "spills" };
            hits.push(Hit::new(
                Rule::TextSpill,
                id,
                format!(
                    "text {how} {}px past the {edge} edge of `{}`",
                    round(over),
                    holder.name()
                ),
            ));
            return;
        }
        // Descendants can't spill past their own scroller or clipping box.
        check_x &= style.overflow_x == "visible";
        check_y &= style.overflow_y == "visible";
        if !(check_x || check_y) || !holder.in_flow() || spills.contains(&at) {
            return;
        }
    }
}

fn text_overlap(page: &Page, hits: &mut Vec<Hit>) {
    let clipped = |id: usize| {
        std::iter::once(id)
            .chain(page.ancestors(id))
            .filter(|a| page.els[*a].style.overflow_x != "visible")
            .try_fold(page.els[id].text_rect?, |rect, a| {
                rect.intersect(page.els[a].rect)
            })
    };
    let mut texts: Vec<(usize, Rect, Option<usize>)> = (0..page.els.len())
        .filter(|id| {
            page.els[*id].shown() && !page.els[*id].text.is_empty() && !page.els[*id].aria_hidden
        })
        .filter_map(|id| Some((id, clipped(id)?, page.layer(id))))
        .collect();
    // Only compare boxes whose vertical spans meet. Paint order can
    // differ from DOM order, which determines blame and the first example.
    texts.sort_unstable_by(|a, b| a.1.y.total_cmp(&b.1.y));
    let mut overlaps = vec![];
    for (i, &(a, first, layer_a)) in texts.iter().enumerate() {
        for &(b, second, layer_b) in &texts[i + 1..] {
            if second.y >= first.bottom() {
                break;
            }
            if layer_a != layer_b {
                continue;
            }
            let Some(shared) = first.intersect(second) else {
                continue;
            };
            let (earlier, later) = (a.min(b), a.max(b));
            if shared.w >= 4.0
                && shared.h >= 0.5 * first.h.min(second.h)
                && !page.ancestors(later).any(|x| x == earlier)
            {
                overlaps.push((earlier, later, shared));
            }
        }
    }
    overlaps.sort_unstable_by_key(|&(a, b, _)| (a, b));
    for (a, b, shared) in overlaps {
        hits.push(Hit::new(
            Rule::TextOverlap,
            b,
            format!(
                "text overlaps `{}` by {}x{}px",
                page.els[a].name(),
                round(shared.w),
                round(shared.h)
            ),
        ));
    }
}

/// One row whose trailing control does not line up with the same control in the
/// other rows.
fn row_outlier(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    if !page.els[id].stacks_vertically() {
        return;
    }
    let ends: Vec<(usize, usize)> = page
        .flow_children(id)
        .filter_map(|row| Some((row, trailing(page, row)?)))
        .collect();
    let Some((first, end)) = ends.first().copied() else {
        return;
    };
    let ends: Vec<(usize, f64)> = ends
        .into_iter()
        .filter(|(row, last)| page.alike(first, *row) && page.alike(end, *last))
        .map(|(row, last)| (row, page.els[last].rect.right()))
        .collect();
    let stacked = ends
        .windows(2)
        .all(|w| page.els[w[1].0].rect.y >= page.els[w[0].0].rect.bottom() - 1.0);
    if ends.len() < 3 || !stacked {
        return;
    }
    let agree = |x: f64| ends.iter().filter(|(_, y)| (x - y).abs() <= 1.0).count();
    let Some(common) = ends.iter().map(|e| e.1).max_by_key(|x| agree(*x)) else {
        return;
    };
    if agree(common) * 10 < ends.len() * 6 {
        return;
    }
    for (row, x) in &ends {
        let off = (x - common).abs();
        if off >= 2.0 {
            let message = format!("trailing control sits {}px off the other rows", round(off));
            hits.push(Hit::new(Rule::RowOutlier, *row, message));
        }
    }
}

/// The page scrolls although a full-height pane inside it already does.
pub fn page_scroll(page: &Page) -> Option<Hit> {
    let pane = page.els.iter().position(|el| {
        el.shown()
            && el.in_flow()
            && !matches!(el.tag.as_str(), "html" | "body" | "textarea" | "pre")
            && matches!(el.style.overflow_y.as_str(), "auto" | "scroll")
            && el.rect.h >= 0.5 * page.viewport.h
            && el.rect.w >= 0.4 * page.viewport.w
            && el.rect.h <= page.viewport.h
    })?;
    // Content inside the pane extends past it legitimately; look for elements
    // outside every scrolling or clipping ancestor.
    let lowest = (0..page.els.len())
        .filter(|id| {
            let el = &page.els[*id];
            el.rect.bottom() - page.viewport.h > 4.0 && el.shown() && el.in_flow()
        })
        .filter(|id| {
            !page
                .ancestors(*id)
                .any(|a| page.els[a].style.overflow_y != "visible" || !page.els[a].in_flow())
        })
        .map(|id| page.els[id].rect.bottom())
        .reduce(f64::max)?;
    // A long document that happens to contain a tall scrolling block is meant to
    // scroll. An app pane sits at the end of its page.
    let excess = lowest - page.viewport.h;
    if lowest - page.els[pane].rect.bottom() > 0.25 * page.viewport.h {
        return None;
    }
    Some(Hit::new(
        Rule::PageScroll,
        pane,
        format!(
            "page is {}px taller than the window although this pane scrolls",
            round(excess)
        ),
    ))
}
