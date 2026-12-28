//! Compare the visible labels and icons of neighbouring controls, not the
//! default font of a toolbar or the size of an icon's padded hit area.
use super::{El, Hit, ICON, Page, Rule, Side, round};

fn action(el: &El) -> bool {
    el.tag == "button" || matches!(el.role.as_str(), "button" | "combobox" | "tab")
}

fn peer(page: &Page, a: usize, side: Side) -> Option<usize> {
    let b = page.neighbour(a, side)?;
    let (left, right) = (&page.els[a], &page.els[b]);
    if !action(right) || left.has_popup != right.has_popup {
        return None;
    }
    // Two adjacent pickers may use entirely different trigger components.
    if !left.has_popup && (left.role != right.role || !page.alike(a, b)) {
        return None;
    }
    let (x, y) = (left.rect, right.rect);
    let gap = x.x.max(y.x) - x.right().min(y.right());
    // Blitz snaps positions and widths separately. Touching buttons can
    // appear to overlap by one layout unit when the label widths vary.
    const UNIT: f64 = 1.0 / 64.0;
    ((-UNIT..=16.0 + UNIT).contains(&gap)
        && (x.y - y.y).abs() <= 1.0
        && (x.h - y.h).abs() <= 1.0
        && left.border_sides() == right.border_sides()
        && left.has_fill() == right.has_fill()
        && left.style.background.distance(right.style.background) < 4.0)
        .then_some(b)
}

#[derive(Default, PartialEq)]
struct Parts {
    font: Option<f64>,
    leading: Option<f64>,
    trailing: Option<f64>,
}

fn parts(page: &Page, id: usize) -> Option<Parts> {
    let mut parts = Parts::default();
    let mut label_center = None;
    let mut stack = vec![id];
    while let Some(at) = stack.pop() {
        let el = &page.els[at];
        if el.lines > 1 || (at != id && el.is_control()) {
            return None;
        }
        // The first label carries the value. Later text may be a badge,
        // keyboard shortcut or other secondary information.
        if parts.font.is_none()
            && !el.text.is_empty()
            && let Some(line) = el.text_rect
        {
            parts.font = Some(el.style.font_size);
            label_center = Some(line.x + line.w / 2.0);
        }
        if el.tag == "svg" && el.rect.w <= ICON && (el.rect.w - el.rect.h).abs() <= 1.0 {
            // A button can own its text directly. Child order alone can't
            // distinguish a leading icon from a trailing disclosure arrow.
            if label_center.is_none_or(|x| el.rect.x + el.rect.w / 2.0 < x) {
                parts.leading = Some(el.rect.w);
            } else {
                parts.trailing = Some(el.rect.w);
            }
        }
        stack.extend(page.flow_children(at).rev());
    }
    Some(parts)
}

pub(super) fn check(page: &Page, id: usize) -> Option<Hit> {
    let el = &page.els[id];
    if !action(el) || !el.paints_in_flow() {
        return None;
    }
    let next = peer(page, id, Side::Bottom)?;
    let (p, q) = (parts(page, id)?, parts(page, next)?);
    if p.font.is_some() != q.font.is_some() {
        return None; // Icon-only action beside a labelled button.
    }
    let mut differences = Vec::new();
    for (part, x, y) in [
        ("label font", p.font, q.font),
        ("icon box", p.leading, q.leading),
        ("trailing icon box", p.trailing, q.trailing),
    ] {
        if let (Some(x), Some(y)) = (x, y)
            && (x - y).abs() >= 1.0
        {
            differences.push(format!("{part} {}px vs {}px", round(x), round(y)));
        }
    }
    if differences.is_empty() {
        return None;
    }

    // A B A: report B against the following A, not both pairs.
    let matches_first = |other| parts(page, other).is_some_and(|sizes| sizes == p);
    if peer(page, next, Side::Bottom).is_some_and(matches_first) {
        return None;
    }
    // A A B: the previous control tells us which one to flag.
    let owner = if peer(page, id, Side::Top).is_some_and(matches_first) {
        next
    } else {
        id
    };
    let message = format!("adjacent controls differ: {}", differences.join(", "));
    Some(Hit::new(Rule::PeerSize, owner, message))
}

/// Two distinct targets interfere even if neither contains text. Measure
/// buttons, not their icons, and leave ordinary inline links alone.
pub(super) fn crowded(page: &Page, id: usize) -> Option<Hit> {
    let active = |el: &El| {
        action(el)
            && el.paints_in_flow()
            && !el.disabled
            && !el.name_hidden
            && !el.style.animated
            && el.rect.w > 2.0
            && el.rect.h > 2.0
    };
    let a = &page.els[id];
    if !active(a) {
        return None;
    }
    let next = page.neighbour(id, Side::Bottom)?;
    let b = &page.els[next];
    if !active(b) || super::bounds::concealed(page, id) {
        return None;
    }
    let (x, y) = (a.rect, b.rect);
    let message = if let Some(shared) = x.intersect(y)
        && shared.w >= 4.0
        && shared.h >= 4.0
    {
        format!(
            "control overlaps `{}` by {}x{}px",
            a.name(),
            round(shared.w),
            round(shared.h)
        )
    } else {
        // Tiny neighbours are usable when there is room around them.
        let small = |el: &El| {
            el.rect.w < 24.0
                && el.rect.h < 24.0
                && !el
                    .children
                    .iter()
                    .any(|&kid| page.els[kid].tag == "::pseudo")
        };
        let distance = (x.x - y.x + (x.w - y.w) / 2.0).hypot(x.y - y.y + (x.h - y.h) / 2.0);
        if !small(a) || !small(b) || distance >= 23.5 {
            return None;
        }
        format!(
            "small controls only {}px apart centre to centre",
            round(distance)
        )
    };
    Some(Hit::new(Rule::CrowdedActions, next, message))
}

/// A compact two-part row. Do not infer the intended layout of whole
/// toolbars, stacked forms, multiline descriptions or groups of badges.
pub(super) fn row(page: &Page, id: usize, aligned: bool, wrapped: bool) -> Option<Hit> {
    let row = &page.els[id];
    if !row.style.display.ends_with("flex")
        || row.style.flex_direction != "row"
        || row.text_rect.is_some()
        || row.name_hidden
    {
        return None;
    }
    let mut children = page.flow_children(id);
    let (a, b) = (children.next()?, children.next()?);
    if children.next().is_some() {
        return None;
    }
    let (first, second) = (&page.els[a], &page.els[b]);
    if wrapped
        && row.style.flex_wrap
        && action(second)
        && second.rect.y >= first.rect.bottom() - 1.0
        && second.rect.w <= row.rect.w / 3.0
        && first.rect.w >= row.rect.w * 0.65
        && first.rect.h <= 48.0
        && std::iter::successors(Some(a), |at| page.only_flow_child(*at)).any(|at| {
            let el = &page.els[at];
            el.lines == 1
                && el.style.text_overflow == "ellipsis"
                && matches!(el.style.overflow_x.as_str(), "hidden" | "clip")
        })
    {
        return Some(Hit::new(
            Rule::WrappedAction,
            id,
            format!(
                "{}px action wraps alone below a label that can truncate",
                round(second.rect.w)
            ),
        ));
    }
    if !aligned
        || !matches!(first.tag.as_str(), "svg" | "img")
        || first.rect.w > ICON
        || first.rect.h > ICON
        || first.rect.h < 12.0
        || second.lines != 1
        || second.text.is_empty()
    {
        return None;
    }
    let line = second.text_rect?;
    let icon = first.rect;
    let gap = line.x - icon.right();
    let drift = (icon.y + icon.h * 0.5 - line.y - line.h * 0.5).abs();
    if !(0.0..=16.0).contains(&gap)
        || !(4.0..=12.0).contains(&drift)
        || icon.y >= line.bottom()
        || icon.bottom() <= line.y
    {
        return None;
    }
    Some(Hit::new(
        Rule::RowAlignment,
        id,
        format!(
            "icon and single-line label centres differ by {}px vertically",
            round(drift)
        ),
    ))
}
