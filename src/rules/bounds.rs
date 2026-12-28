//! Boundaries for boxes, independent of the text they contain.
use super::{El, Hit, Page, Rect, Rule, round};

/// Clipped subtrees can retain full-size children even at zero width or height.
pub(super) fn concealed(page: &Page, id: usize) -> bool {
    page.ancestors(id).any(|a| {
        let el = &page.els[a];
        el.aria_hidden
            || (el.style.overflow_x != "visible" && el.rect.w <= 2.0)
            || (el.style.overflow_y != "visible" && el.rect.h <= 2.0)
    })
}

fn action(el: &El) -> bool {
    el.is_control()
        && !matches!(el.tag.as_str(), "label" | "option")
        && el.style.display != "inline"
}

/// A local scrollport owns overflow on its axis. A crop is normal for media,
/// but cutting through an action can make it unusable.
pub(super) fn check(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    let el = &page.els[id];
    if !el.in_flow() || el.aria_hidden || el.rect.w <= 2.0 || el.rect.h <= 2.0 {
        return;
    }
    let media = matches!(el.tag.as_str(), "img" | "video" | "canvas");
    let bounded = media || action(el);
    let rect = el.rect;
    let wide = rect.right() > page.viewport.right() + SLACK || rect.x < -SLACK;
    if !(bounded || wide && el.ink.is_some() && el.style.display != "inline") || concealed(page, id)
    {
        return;
    }

    let mut x = true;
    let mut y = bounded;
    for at in page.ancestors(id) {
        let parent = &page.els[at];
        if parent.style.animated {
            return;
        }
        if matches!(parent.tag.as_str(), "body" | "html") {
            break;
        }
        let outer = parent.rect;
        let ox = parent.style.overflow_x.as_str();
        let oy = parent.style.overflow_y.as_str();
        let clips = |mode: &str| matches!(mode, "hidden" | "clip");
        let frame = parent.is_surface() || media && parent.is_control();
        if bounded
            && outer.intersect(rect).is_some()
            && let Some((edge, amount)) = excess(
                rect,
                outer,
                x && (frame && ox == "visible" || !media && clips(ox)),
                y && (frame && oy == "visible" || !media && clips(oy)),
            )
        {
            hits.push(Hit::new(
                Rule::BoxSpill,
                id,
                format!(
                    "{} extends {}px past the {edge} edge of `{}`",
                    if media { "media" } else { "control" },
                    round(amount),
                    parent.name()
                ),
            ));
            return;
        }
        // Report the first box that escapes, not all its descendants.
        x &= ox == "visible" && outer.x >= -SLACK && outer.right() <= page.viewport.right() + SLACK;
        y &= oy == "visible";
        if !parent.in_flow() || !(x || y) {
            return;
        }
    }
    if x && wide
        && let Some((side, amount)) = excess(rect, page.viewport, true, false)
    {
        hits.push(Hit::new(
            Rule::BoxSpill,
            id,
            format!(
                "box extends {}px past the {side} edge of the viewport",
                round(amount)
            ),
        ));
    }
}

const SLACK: f64 = 6.0;

pub(super) fn excess(inner: Rect, outer: Rect, x: bool, y: bool) -> Option<(&'static str, f64)> {
    [
        ("right", inner.right() - outer.right(), x),
        ("left", outer.x - inner.x, x),
        ("bottom", inner.bottom() - outer.bottom(), y),
        ("top", outer.y - inner.y, y),
    ]
    .into_iter()
    .find_map(|(edge, amount, enabled)| (enabled && amount > SLACK).then_some((edge, amount)))
}
