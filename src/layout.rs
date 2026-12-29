//! Lays a DOM snapshot out with Blitz and extracts the box model.

use crate::model::{El, Page, Rect, Rgba, SIDES, Side, Style};
use blitz_dom::{BaseDocument, DocumentConfig, FontContext, Node, NodeData, NodeId};
use blitz_html::HtmlDocument;
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use cssparser::{Parser, Token};
use data_url::DataUrl;
use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ORIGIN: &str = "http://togi.invalid/";

// Blitz 0.3.0-beta.8 always returns false for :focus-visible. Togi only
// moves focus by keyboard, so match it as :focus with the same specificity.
// Tokenize to leave escaped utility names, strings, URLs and comments alone.
fn keyboard_css(css: &str) -> Cow<'_, str> {
    if !css.contains(":focus-visible") {
        return Cow::Borrowed(css);
    }
    fn visit(input: &mut Parser<'_>, edits: &mut Vec<std::ops::Range<usize>>) {
        let mut colon = None;
        while let Ok(token) = input.next_including_whitespace_and_comments() {
            match token {
                Token::Colon => {
                    colon = Some(input.position().byte_index());
                    continue;
                }
                Token::Ident(name)
                    if let Some(start) = colon
                        && name.eq_ignore_ascii_case("focus-visible") =>
                {
                    edits.push(start..input.position().byte_index());
                }
                Token::CurlyBracketBlock | Token::ParenthesisBlock | Token::Function(_) => {
                    let _ = input.parse_nested_block::<_, _, ()>(|nested| {
                        visit(nested, edits);
                        Ok(())
                    });
                }
                _ => {}
            }
            colon = None;
        }
    }
    let mut edits = vec![];
    visit(&mut Parser::new(css), &mut edits);
    if edits.is_empty() {
        return Cow::Borrowed(css);
    }
    let mut output = String::with_capacity(css.len());
    let mut start = 0;
    for edit in edits {
        output.push_str(&css[start..edit.start]);
        output.push_str("focus");
        start = edit.end;
    }
    output.push_str(&css[start..]);
    Cow::Owned(output)
}

// Snapshot and replay documents wrap inline sheets in literal style tags.
fn keyboard_html(html: &str) -> Cow<'_, str> {
    if !html.contains(":focus-visible") {
        return Cow::Borrowed(html);
    }
    let mut output = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((head, after)) = rest.split_once("<style>")
        && let Some((css, tail)) = after.split_once("</style>")
    {
        output.push_str(head);
        output.push_str("<style>");
        output.push_str(&keyboard_css(css));
        output.push_str("</style>");
        rest = tail;
    }
    output.push_str(rest);
    Cow::Owned(output)
}

/// Serves stylesheets, fonts and images from the build directory only.
struct BuildFiles(PathBuf);

impl NetProvider for BuildFiles {
    fn fetch(&self, _doc: usize, request: Request, handler: Box<dyn NetHandler>) {
        let url = request.url.to_string();
        if request.url.scheme() == "data" {
            return match data_url(&url) {
                Some(bytes) => handler.bytes(url, Bytes::from(bytes)),
                None => handler.error(url, "unsupported data URL".into()),
            };
        }
        let path = self.0.join(request.url.path().trim_start_matches('/'));
        let inside = path
            .canonicalize()
            .is_ok_and(|path| path.starts_with(&self.0));
        match std::fs::read(&path) {
            Ok(bytes) if inside && url.starts_with(ORIGIN) => {
                let bytes = if request.url.path().ends_with(".css")
                    && let Ok(css) = std::str::from_utf8(&bytes)
                    && let Cow::Owned(adapted) = keyboard_css(css)
                {
                    adapted.into_bytes()
                } else {
                    bytes
                };
                handler.bytes(url, Bytes::from(bytes))
            }
            _ => handler.error(url, "outside the build directory".into()),
        }
    }
}

fn data_url(url: &str) -> Option<Vec<u8>> {
    let (body, _) = DataUrl::process(url).ok()?.decode_to_vec().ok()?;
    Some(body)
}

pub struct Rendered {
    doc: HtmlDocument,
    pub page: Page,
    /// Model index to Blitz node, for restyling elements on focus.
    nodes: Vec<NodeId>,
}

pub fn render(
    html: &str,
    root: &Path,
    size: (u32, u32),
    dark: bool,
    fonts: &FontContext,
) -> Rendered {
    let scheme = if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    };
    // Blitz leaves `:has()` off, but shipped stylesheets rely on it.
    stylo_static_prefs::set_pref!("layout.css.has-selector.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.grid-template-subgrid-value.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.line-clamp.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.display-webkit-box.enabled", true);
    // Preserve paint overrides for the text contrast check.
    stylo_static_prefs::set_pref!("layout.css.webkit-text-fill-color.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.background-clip.text.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.backdrop-filter.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.masking.enabled", true);
    let mut doc = HtmlDocument::from_html(
        &keyboard_html(html),
        DocumentConfig {
            viewport: Some(Viewport::new(size.0, size.1, 1.0, scheme)),
            base_url: Some(ORIGIN.into()),
            net_provider: Some(Arc::new(BuildFiles(root.to_path_buf()))),
            font_ctx: Some(fonts.clone()),
            ..Default::default()
        },
    );
    // Stylesheets request fonts and images once parsed, so settle in passes.
    for _ in 0..4 {
        doc.resolve_at_frame_time();
    }
    let (page, nodes) = extract(&doc, size, dark);
    Rendered { doc, page, nodes }
}

impl Rendered {
    /// Resolve extra paint properties only for rules that need them.
    /// Contrast depends on every ancestor; empty markers only on themselves.
    pub fn resolve_paint(&mut self, contrast: bool) {
        for (el, &node) in self.page.els.iter_mut().zip(&self.nodes) {
            if !el.style.visible || el.style.paint_effect || (!contrast && el.role != "img") {
                continue;
            }
            let get = |name: &str| self.doc.resolved_style_value(node, name);
            el.style.paint_effect = get("text-shadow") != "none"
                || get("filter") != "none"
                || get("backdrop-filter") != "none"
                || get("mix-blend-mode") != "normal"
                || get("background-clip") == "text"
                || get("clip") != "auto"
                || get("clip-path") != "none"
                || get("mask-image") != "none";
            if contrast && el.text_rect.is_some() && !el.style.paint_effect {
                el.style.foreground = match get("-webkit-text-fill-color").as_str() {
                    "currentcolor" => parse_color(&get("color")),
                    fill => parse_color(fill),
                };
            }
        }
    }

    pub fn prepare_keyboard_focus(&mut self) {
        if self.doc.get_focussed_node_id().is_some() {
            self.doc.clear_focus();
        }
        // A captured story may omit the app shell's keyboard listener.
        let root = self.doc.root_element().id;
        let key = blitz_dom::QualName::new(None, Default::default(), "data-keyboard-focus".into());
        self.doc.mutate().set_attribute(root, key, "");
        self.doc.resolve_at_frame_time();
    }

    pub fn focus(&mut self, id: usize) {
        self.doc.set_focus_to(self.nodes[id]);
        self.doc.resolve_at_frame_time();
    }

    /// Outline, shadow and border of an element and its closest ancestors.
    pub fn frames(&self, id: usize, depth: usize) -> impl Iterator<Item = (usize, Frame)> {
        std::iter::once(id)
            .chain(self.page.ancestors(id).take(depth))
            .map(|el| (el, frame(&self.doc, self.nodes[el])))
    }
}

/// The paint that can draw a line around an element.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub outline: Option<String>,
    pub shadow: Option<String>,
    pub border: Option<String>,
}

fn frame(doc: &BaseDocument, node: NodeId) -> Frame {
    let get = |name: &str| doc.resolved_style_value(node, name);
    let outline = {
        let width = px(&get("outline-width"));
        let style = get("outline-style");
        let color = get("outline-color");
        (width > 0.0 && style != "none" && parse_color(&color).alpha() > 0.02)
            .then(|| format!("{width}px {style}"))
    };
    let shadow = get("box-shadow");
    let border = (px(&get("border-top-width")) > 0.0)
        .then(|| get("border-top-color"))
        .filter(|color| parse_color(color).alpha() > 0.02);
    Frame {
        outline,
        shadow: painted_layers(&shadow, true)
            .last()
            .map(|layer| layer.to_string()),
        border,
    }
}

pub fn px(value: &str) -> f64 {
    value
        .split_whitespace()
        .next()
        .and_then(|v| v.trim_end_matches("px").parse().ok())
        .unwrap_or(0.0)
}

fn try_parse_color(value: &str) -> Option<Rgba> {
    let color = color::parse_color(value).ok()?;
    Some(Rgba(color.to_alpha_color::<color::Srgb>().components))
}

pub fn parse_color(value: &str) -> Rgba {
    try_parse_color(value).unwrap_or_default()
}

/// Splits on commas outside parentheses.
fn layers(value: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0, 0, vec![]);
    for (i, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(value[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(value[start..].trim());
    out
}

/// The shadow layers that paint something. Utility frameworks pad the list with
/// transparent placeholders.
fn painted_layers(value: &str, include_inset: bool) -> Vec<&str> {
    if value == "none" {
        return vec![];
    }
    let paints = |layer: &&str| {
        let end = layer.find(')').map_or(0, |i| i + 1);
        let color = if end > 0 {
            &layer[..end]
        } else {
            layer.split_whitespace().next().unwrap_or("")
        };
        let lengths = &layer[color.len()..];
        parse_color(color).alpha() > 0.02
            && (include_inset || !layer.contains("inset"))
            && lengths
                .split_whitespace()
                .any(|v| v.ends_with("px") && px(v) != 0.0)
    };
    layers(value).into_iter().filter(paints).collect()
}

/// The colour of a shadow layer that draws a thin, sharp line on every side.
fn ring(layer: &str) -> Option<Rgba> {
    let color = &layer[..layer.find(')')? + 1];
    let mut lengths = layer[color.len()..]
        .split_whitespace()
        .filter(|v| v.ends_with("px"))
        .map(px);
    let (x, y, blur, spread) = (
        lengths.next()?,
        lengths.next()?,
        lengths.next()?,
        lengths.next()?,
    );
    (x == 0.0 && y == 0.0 && blur == 0.0 && (0.5..=4.0).contains(&spread))
        .then(|| parse_color(color))
}

fn style(doc: &BaseDocument, node: NodeId, parent: Option<&Style>) -> Style {
    let get = |name: &str| doc.resolved_style_value(node, name);
    let quad = |prefix: &str, suffix: &str| -> [f64; 4] {
        ["top", "right", "bottom", "left"].map(|side| px(&get(&format!("{prefix}-{side}{suffix}"))))
    };
    let position = get("position");
    let display = get("display");
    // Blitz lays out subgrids as independent grids. The shorthand retains
    // the computed track list even when the longhand returns used widths.
    let (column_subgrid, icon_track_gap) = if display.ends_with("grid") {
        let template = get("grid-template");
        let columns = template.rsplit_once(" / ").map(|(_, cols)| cols);
        let gap = get("column-gap");
        let icon_gap = match columns {
            Some(cols) if cols.starts_with("max-content ") => Some(px(&gap)),
            Some("subgrid") => parent.and_then(|p| p.icon_track_gap).map(|inherited| {
                if gap == "normal" { inherited } else { px(&gap) }
            }),
            _ => None,
        };
        (columns == Some("subgrid"), icon_gap)
    } else {
        (false, None)
    };
    let text_overflow = get("text-overflow");
    let overflow_x = get("overflow-x");
    let box_shadow = get("box-shadow");
    let background = try_parse_color(&get("background-color"));
    let opacity: f32 = get("opacity").parse().unwrap_or(1.0);
    let visibility_hidden = get("visibility") != "visible";
    Style {
        // Servo does not expose the legacy -webkit-line-clamp shorthand.
        line_clamp: matches!(display.as_str(), "-webkit-box" | "-webkit-inline-box")
            || !matches!(get("line-clamp").as_str(), "" | "none"),
        display,
        icon_track_gap,
        column_subgrid,
        sticky_bottom: (position == "sticky")
            .then(|| get("bottom"))
            .filter(|value| value.ends_with("px"))
            .map(|value| px(&value)),
        position,
        float: get("float"),
        flex_direction: get("flex-direction"),
        flex_wrap: get("flex-wrap") == "wrap",
        text_align: get("text-align"),
        font_size: px(&get("font-size")),
        capped_ellipsis: text_overflow == "ellipsis"
            && matches!(overflow_x.as_str(), "hidden" | "clip")
            && get("max-width") == "100%",
        overflow_x,
        overflow_y: get("overflow-y"),
        text_overflow,
        grows: get("min-width").ends_with("-content"),
        cursor: get("cursor"),
        // Treats a hidden or fully transparent ancestor as hiding its subtree.
        visibility_hidden,
        visible: !visibility_hidden && opacity > 0.02 && parent.is_none_or(|p| p.visible),
        foreground: Rgba::default(),
        paint_effect: background.is_none() || opacity < 1.0 || box_shadow.contains("inset"),
        background: background.unwrap_or_default(),
        background_image: get("background-image") != "none",
        shadow: painted_layers(&box_shadow, false)
            .into_iter()
            .any(|layer| ring(layer).is_none()),
        ring: painted_layers(&box_shadow, true).into_iter().find_map(ring),
        border_width: quad("border", "-width"),
        border_color: SIDES.map(|side| {
            let side = match side {
                Side::Top => "top",
                Side::Right => "right",
                Side::Bottom => "bottom",
                Side::Left => "left",
            };
            match get(&format!("border-{side}-style")).as_str() {
                "none" | "hidden" => Rgba::default(),
                _ => parse_color(&get(&format!("border-{side}-color"))),
            }
        }),
        padding: quad("padding", ""),
        margin: quad("margin", ""),
        animated: get("animation-name") != "none",
    }
}

/// The element's own text, including text placed straight in a flex or grid
/// container, which the engine wraps in anonymous blocks.
fn text_box(doc: &BaseDocument, node: &Node) -> Option<(Rect, usize)> {
    inline_box(doc, node).or_else(|| {
        let children = node.layout_children.borrow();
        children
            .as_ref()?
            .iter()
            .filter_map(|id| doc.get_node(*id))
            .filter(|child| matches!(child.data, NodeData::AnonymousBlock(_)))
            .filter_map(|child| inline_box(doc, child))
            .reduce(|a, b| (a.0.union(b.0), a.1.max(b.1)))
    })
}

fn inline_box(doc: &BaseDocument, node: &Node) -> Option<(Rect, usize)> {
    let layout = &node.element_data()?.inline_layout_data.as_ref()?.layout;
    let outer = doc.get_client_bounding_rect(node.id)?;
    let geometry = node.unrounded_layout();
    let left = outer.x + f64::from(geometry.border.left + geometry.padding.left);
    let top = outer.y + f64::from(geometry.border.top + geometry.padding.top);
    let mut all: Option<Rect> = None;
    let mut lines = 0;
    for line in layout.lines() {
        let m = line.metrics();
        let width = f64::from(m.advance - m.hanging_advance);
        if width <= 0.0 {
            continue;
        }
        lines += 1;
        let rect = Rect {
            x: left + f64::from(m.offset),
            y: top + f64::from(m.block_min_coord),
            w: width,
            h: f64::from(m.block_max_coord - m.block_min_coord),
        };
        all = Some(all.map_or(rect, |sum| sum.union(rect)));
    }
    all.map(|rect| (rect, lines))
}

/// The translation of an element's own transform. Layout ignores transforms, and
/// scaling or rotating a box does not change how its parts line up.
fn shift(node: &Node) -> (f64, f64) {
    node.transform().as_deref().map_or((0.0, 0.0), |matrix| {
        let [a, b, c, d, x, y] = matrix.as_coeffs();
        let still = [a - 1.0, b, c, d - 1.0].iter().all(|v| v.abs() < 1e-6);
        if still { (x, y) } else { (0.0, 0.0) }
    })
}

fn name_hint(doc: &BaseDocument, node: &Node, tag: &str) -> bool {
    let supplied = |attr: &str| node.attr(attr.into()).is_some_and(|s| !s.trim().is_empty());
    if supplied("aria-label") || supplied("title") || tag == "img" && supplied("alt") {
        return true;
    }
    // A reference can name the control even when its target is hidden.
    // Don't follow chains or count a self-reference.
    if node.attr("aria-labelledby".into()).is_some_and(|ids| {
        ids.split_whitespace()
            .filter_map(|id| doc.get_element_by_id(id))
            .any(|target| target != node.id)
    }) {
        return true;
    }
    // Extraction treats SVGs as leaves, so check their title here.
    tag == "svg"
        && node
            .children
            .iter()
            .filter_map(|id| doc.get_node(*id))
            .any(|child| {
                child
                    .element_data()
                    .is_some_and(|data| &*data.name.local == "title")
                    && !child.text_content().trim().is_empty()
            })
}

fn extract(doc: &BaseDocument, size: (u32, u32), dark: bool) -> (Page, Vec<NodeId>) {
    let mut els: Vec<El> = vec![];
    let mut submits = Vec::new();
    let mut labelled = HashSet::new();
    let mut nodes = vec![];
    let canvas = if dark {
        Rgba([0.07, 0.07, 0.07, 1.0])
    } else {
        Rgba([1.0; 4])
    };
    let mut stack = vec![(doc.root_element().id, None::<usize>)];
    // How far transforms move each element from where layout put it.
    let mut shifts: Vec<(f64, f64)> = vec![];
    while let Some((id, parent)) = stack.pop() {
        let Some(node) = doc.get_node(id) else {
            continue;
        };
        if !matches!(node.data, NodeData::Element(_)) {
            continue;
        }
        let data = node.element_data().expect("element node");
        let tag = data.name.local.to_string();
        if tag == "head" {
            continue;
        }
        let pseudo = parent.is_some_and(|p: usize| {
            doc.get_node(nodes[p])
                .is_some_and(|host: &Node| host.before() == Some(id) || host.after() == Some(id))
        });
        let attr = |name: &str| {
            data.attrs
                .iter()
                .find(|a| &*a.name.local == name)
                .map(|a| a.value.to_string())
                .unwrap_or_default()
        };
        let style = style(doc, id, parent.map(|p| &els[p].style));
        let inherited = parent.map_or((0.0, 0.0), |p| shifts[p]);
        let own = shift(node);
        let shift = (inherited.0 + own.0, inherited.1 + own.1);
        let rect = doc
            .get_client_bounding_rect(id)
            .map(|r| Rect {
                x: r.x,
                y: r.y,
                w: r.width,
                h: r.height,
            })
            .unwrap_or_default()
            .moved(shift);
        let backdrop = parent.map_or(canvas, |p| els[p].style.background.over(els[p].backdrop));
        let text_box = text_box(doc, node);
        let own_text: String = node
            .children
            .iter()
            .filter_map(|child| {
                doc.get_node(*child)?
                    .text_data()
                    .map(|t| t.content.to_string())
            })
            .collect::<Vec<_>>()
            .join(" ");
        let hidden = style.display == "none";
        let aria_hidden = attr("aria-hidden") == "true";
        if tag == "label"
            && let Some(target) = node
                .attr("for".into())
                .and_then(|id| doc.get_element_by_id(id))
        {
            labelled.insert(target);
        }
        let at = els.len();
        if match tag.as_str() {
            "button" => !matches!(
                attr("type").to_ascii_lowercase().as_str(),
                "button" | "reset"
            ),
            "input" => matches!(
                attr("type").to_ascii_lowercase().as_str(),
                "submit" | "image"
            ),
            _ => false,
        } {
            submits.push(at);
        }
        els.push(El {
            parent,
            children: vec![],
            tag: if pseudo {
                "::pseudo".into()
            } else {
                tag.clone()
            },
            class: attr("class"),
            role: attr("role"),
            submit_form: None,
            editable: matches!(attr("contenteditable").as_str(), "true" | "plaintext-only"),
            focusable: node.is_focussable()
                && attr("tabindex") != "-1"
                && attr("disabled").is_empty(),
            aria_hidden,
            name_hidden: aria_hidden
                || node.attr("inert".into()).is_some()
                || parent.is_some_and(|p| els[p].name_hidden),
            link: tag == "a" && node.attr("href".into()).is_some(),
            name_hint: name_hint(doc, node, &tag),
            disabled: data.has_attr(blitz_dom::local_name!("disabled"))
                || attr("aria-disabled").eq_ignore_ascii_case("true"),
            has_popup: matches!(
                attr("aria-haspopup").as_str(),
                "true" | "menu" | "listbox" | "tree" | "grid" | "dialog"
            ),
            rect,
            style,
            text_rect: text_box.map(|t| t.0.moved(shift)),
            lines: text_box.map_or(0, |t| t.1),
            text: own_text.split_whitespace().collect::<Vec<_>>().join(" "),
            backdrop,
            ink: None,
        });
        shifts.push(shift);
        nodes.push(id);
        if let Some(parent) = parent {
            els[parent].children.push(at);
        }
        if hidden || tag == "svg" {
            continue;
        }
        let kids: Vec<NodeId> = node
            .before()
            .into_iter()
            .chain(node.children.iter().copied())
            .chain(node.after())
            .collect();
        stack.extend(kids.into_iter().rev().map(|child| (child, Some(at))));
    }
    // An explicit label can come after the button it names.
    if !labelled.is_empty() {
        for (el, node) in els.iter_mut().zip(&nodes) {
            if el.tag == "button" && labelled.contains(node) {
                el.name_hint = true;
            }
        }
    }
    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        w: f64::from(size.0),
        h: f64::from(size.1),
    };
    let mut page = Page { els, viewport };
    // A form attribute overrides nesting and may point forward in the DOM.
    for id in submits {
        let owner = match doc.get_node(nodes[id]).and_then(|n| n.attr("form".into())) {
            Some(name) => doc
                .get_element_by_id(name)
                .and_then(|target| nodes.iter().position(|&node| node == target))
                .filter(|&at| page.els[at].tag == "form"),
            None => page.ancestors(id).find(|&at| page.els[at].tag == "form"),
        };
        page.els[id].submit_form = owner;
    }
    page.compute_ink();
    (page, nodes)
}
