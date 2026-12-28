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
    ((0.0..=16.0).contains(&gap)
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
