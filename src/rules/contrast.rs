//! Very low contrast on known, flat backgrounds. Not a conformance check.

use super::{Hit, Rule};
use crate::model::{Page, Rect, Rgba};
use color::{ColorSpace, OpaqueColor, Srgb};

fn luminance(Rgba([r, g, b, _]): Rgba) -> f32 {
    OpaqueColor::<Srgb>::new(Srgb::clip([r, g, b])).relative_luminance()
}

pub(super) fn check(page: &Page, id: usize, hits: &mut Vec<Hit>) {
    let el = &page.els[id];
    let Some(text) = el.text_rect else { return };
    if el.style.foreground.alpha() <= 0.02 || !el.text.chars().any(char::is_alphanumeric) {
        return;
    }

    // Skip clipped and offscreen text. Line and box edges can round apart.
    let covers = |rect: Rect| {
        rect.intersect(text)
            .is_some_and(|r| r.w + 1.0 >= text.w && r.h + 1.0 >= text.h)
    };
    if !covers(page.viewport) {
        return;
    }

    let background = el.style.background.over(el.backdrop);
    let fg = luminance(el.style.foreground.over(background));
    let bg = luminance(background);
    let ratio = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
    // Below even the minimum for large lettering. Ignore merely muted labels.
    if ratio >= 3.0 {
        return;
    }

    // The synthetic canvas is a guess. Require a real opaque fill under
    // the text, with no intervening images or overlapping paint.
    let mut solid = false;
    let mut child = None;
    for at in std::iter::once(id).chain(page.ancestors(id)) {
        let holder = &page.els[at];
        if holder.aria_hidden
            || holder.disabled
            || holder.is_replaced()
            || holder.tag == "::pseudo"
            || holder.style.paint_effect
            || holder.style.animated
            || holder.rect.w <= 2.0
            || holder.rect.h <= 2.0
            || !covers(holder.rect)
        {
            return;
        }
        if holder.children.iter().any(|&other| {
            Some(other) != child
                && page.els[other]
                    .ink
                    .is_some_and(|ink| ink.intersect(text).is_some())
        }) {
            return;
        }
        child = Some(at);
        if !solid {
            if holder.style.background_image {
                return;
            }
            solid = holder.style.background.alpha() == 1.0;
            if !solid && (!holder.in_flow() || holder.style.position == "sticky") {
                return;
            }
        }
    }
    if solid {
        hits.push(Hit::new(
            Rule::TextContrast,
            id,
            format!("text contrast is only {ratio:.2}:1 against its background"),
        ));
    }
}
