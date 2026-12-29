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

fn padding_box(el: &El) -> Rect {
    let [top, right, bottom, left] = el.style.border_width;
    Rect {
        x: el.rect.x + left,
        y: el.rect.y + top,
        w: el.rect.w - left - right,
        h: el.rect.h - top - bottom,
    }
}

struct PanelView<'a> {
    rect: Rect,
    window: Rect,
    edge: Option<&'a El>,
    scroll: bool,
}

fn panel_view(page: &Page, id: usize) -> Option<PanelView<'_>> {
    let path: Vec<_> = page
        .ancestors(id)
        .take_while(|&at| !matches!(page.els[at].tag.as_str(), "body" | "html"))
        .collect();
    let mut window = page.viewport;
    let mut edge = None;
    let mut scroll = false;
    let (mut top, mut bottom) = (window.y, window.bottom());
    let mut scroll_bottom = None;
    let mut shift = 0.0;

    // Walk outside in so a sticky footer moves its own clip and descendants
    // together. Its nearest scrollport may itself be clipped further out.
    for at in path.into_iter().rev().chain([id]) {
        let el = &page.els[at];
        if el.style.animated {
            return None;
        }
        // Blitz returns normal-flow positions. A bottom inset can pull the
        // footer up, but only to the start of its containing block.
        if let (Some(bottom), Some(limit)) = (el.style.sticky_bottom, scroll_bottom) {
            let parent = &page.els[el.parent?];
            let start = padding_box(parent).y + parent.style.padding[0];
            let target: f64 = limit - bottom - el.rect.h - shift;
            shift += target.max(start).min(el.rect.y) - el.rect.y;
        }
        if at == id {
            break;
        }
        let clip = padding_box(el).moved((0.0, shift));
        let oy = el.style.overflow_y.as_str();
        scroll |= matches!(oy, "auto" | "scroll");
        if matches!(oy, "auto" | "scroll" | "hidden") {
            scroll_bottom = Some(clip.bottom());
        }
        // Keep the lower edge even when a whole wrapper falls below it.
        // That hides the button, not necessarily its owning form.
        if oy != "visible" {
            top = top.max(clip.y);
            if clip.bottom() <= bottom {
                bottom = clip.bottom();
                edge = Some(el);
            }
        }
        if el.style.overflow_x != "visible" {
            let right = window.right().min(clip.right());
            window.x = window.x.max(clip.x);
            window.w = right - window.x;
        }
    }
    window.y = top.min(bottom);
    window.h = bottom - window.y;
    Some(PanelView {
        rect: page.els[id].rect.moved((0.0, shift)),
        window,
        edge,
        scroll,
    })
}

/// Normal content can scroll away. For a visible form, check whether a
/// local panel cuts off its submit action in the initial scroll position.
fn clipped_submit(page: &Page, id: usize, owner: usize) -> Option<Hit> {
    let view = panel_view(page, id)?;
    let panel = view.edge?;
    let button = view.rect;
    let lost = (button.bottom() - view.window.bottom()).min(button.h);
    if !view.scroll
        || lost <= SLACK
        || view.window.w <= 0.0
        || button.right() <= view.window.x
        || button.x >= view.window.right()
        || !page.els[owner].shown()
    {
        return None;
    }
    let form = panel_view(page, owner)?;
    if form.window.intersect(form.rect)?.h <= SLACK {
        return None;
    }
    Some(Hit::new(
        Rule::BoxSpill,
        id,
        format!(
            "submit control has {}px of {}px hidden below `{}`",
            round(lost),
            round(button.h),
            panel.name()
        ),
    ))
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

    if let Some(owner) = el.submit_form
        && let Some(hit) = clipped_submit(page, id, owner)
    {
        hits.push(hit);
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
