//! The plain box model every rule reads. Nothing here knows about Blitz, so
//! rules can be tested on small HTML fixtures through the same extraction path.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn moved(self, (x, y): (f64, f64)) -> Rect {
        Rect {
            x: self.x + x,
            y: self.y + y,
            ..self
        }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
    pub fn union(self, other: Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect {
            x,
            y,
            w: self.right().max(other.right()) - x,
            h: self.bottom().max(other.bottom()) - y,
        }
    }
    pub fn intersect(self, other: Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let rect = Rect {
            x,
            y,
            w: self.right().min(other.right()) - x,
            h: self.bottom().min(other.bottom()) - y,
        };
        (!rect.is_empty()).then_some(rect)
    }
    pub fn edge(&self, side: Side) -> f64 {
        match side {
            Side::Top => self.y,
            Side::Right => self.right(),
            Side::Bottom => self.bottom(),
            Side::Left => self.x,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

pub const SIDES: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];

/// Straight sRGB with alpha, each component in 0..=1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rgba(pub [f32; 4]);

impl Rgba {
    pub fn alpha(&self) -> f32 {
        self.0[3]
    }
    pub fn over(self, below: Rgba) -> Rgba {
        let a = self.alpha();
        let mix = |i: usize| self.0[i] * a + below.0[i] * (1.0 - a);
        Rgba([mix(0), mix(1), mix(2), 1.0])
    }
    /// Largest channel difference, in 0..=255 steps.
    pub fn distance(self, other: Rgba) -> f32 {
        (0..3)
            .map(|i| (self.0[i] - other.0[i]).abs() * 255.0)
            .fold(0.0, f32::max)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Style {
    pub display: String,
    pub position: String,
    pub sticky_bottom: Option<f64>,
    pub float: String,
    pub flex_direction: String,
    pub flex_wrap: bool,
    /// Gap after a leading max-content track, including through column subgrids.
    pub icon_track_gap: Option<f64>,
    pub column_subgrid: bool,
    pub text_align: String,
    pub font_size: f64,
    pub overflow_x: String,
    pub overflow_y: String,
    pub text_overflow: String,
    /// An ellipsized box sized to stay within its containing block.
    pub capped_ellipsis: bool,
    pub line_clamp: bool,
    pub cursor: String,
    /// Has an intrinsic `min-width`, so it always fits its content.
    pub grows: bool,
    /// Unlike visual paint, a name can come from fully transparent text.
    pub visibility_hidden: bool,
    pub visible: bool,
    pub foreground: Rgba,
    /// The visible colours cannot be derived from flat fills alone.
    pub paint_effect: bool,
    pub background: Rgba,
    pub background_image: bool,
    /// Drop shadow with visible paint; inset shadows and rings are excluded.
    pub shadow: bool,
    /// An unblurred, unshifted spread shadow, which looks exactly like a border.
    pub ring: Option<Rgba>,
    pub border_width: [f64; 4],
    pub border_color: [Rgba; 4],
    pub padding: [f64; 4],
    pub margin: [f64; 4],
    pub animated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct El {
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub tag: String,
    pub class: String,
    pub role: String,
    pub editable: bool,
    pub submit_form: Option<usize>,
    pub focusable: bool,
    pub aria_hidden: bool,
    /// This element or an ancestor is aria-hidden or inert.
    pub name_hidden: bool,
    pub link: bool,
    /// A potential name from markup, not counting this element's text.
    pub name_hint: bool,
    pub disabled: bool,
    pub has_popup: bool,
    pub rect: Rect,
    pub style: Style,
    /// Union of the element's own line boxes, trimmed of trailing whitespace.
    pub text_rect: Option<Rect>,
    pub lines: usize,
    pub text: String,
    /// Colour behind this element, after compositing every ancestor.
    pub backdrop: Rgba,
    /// Everything visibly painted by the element and its in-flow descendants.
    pub ink: Option<Rect>,
}

pub struct Page {
    pub els: Vec<El>,
    pub viewport: Rect,
}

const REPLACED: &[&str] = &[
    "img", "svg", "canvas", "video", "iframe", "input", "textarea", "select", "progress", "meter",
    "picture", "object", "embed",
];
const CONTROL_ROLES: &[&str] = &[
    "button",
    "checkbox",
    "radio",
    "switch",
    "textbox",
    "combobox",
    "searchbox",
    "slider",
    "spinbutton",
    "tab",
    "option",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "link",
    "treeitem",
    "gridcell",
];

impl El {
    pub fn is_replaced(&self) -> bool {
        REPLACED.contains(&self.tag.as_str())
    }
    pub fn is_control(&self) -> bool {
        matches!(
            self.tag.as_str(),
            "input" | "textarea" | "select" | "button" | "a" | "summary" | "label" | "option"
        ) || CONTROL_ROLES.contains(&self.role.as_str())
            || self.editable
    }
    pub fn in_flow(&self) -> bool {
        !matches!(self.style.position.as_str(), "absolute" | "fixed")
            && matches!(self.style.float.as_str(), "none" | "")
    }
    pub fn shown(&self) -> bool {
        self.style.visible && self.style.display != "none" && !self.rect.is_empty()
    }
    pub fn paints_in_flow(&self) -> bool {
        self.in_flow() && self.shown() && self.ink.is_some()
    }
    pub fn border_shown(&self, side: Side) -> bool {
        let i = side as usize;
        let color = self.style.border_color[i];
        self.style.border_width[i] >= 0.5
            && color.alpha() > 0.02
            && color.over(self.backdrop).distance(self.backdrop) >= 4.0
    }
    pub fn border_sides(&self) -> usize {
        if self
            .style
            .ring
            .is_some_and(|ring| ring.over(self.backdrop).distance(self.backdrop) >= 4.0)
        {
            return 4;
        }
        SIDES
            .iter()
            .filter(|side| self.border_shown(**side))
            .count()
    }
    pub fn fill_shown(&self) -> bool {
        self.style.background_image
            || (self.style.background.alpha() > 0.02
                && self
                    .style
                    .background
                    .over(self.backdrop)
                    .distance(self.backdrop)
                    >= 3.0)
    }
    /// Has a background colour, even one too close to the backdrop to notice.
    pub fn has_fill(&self) -> bool {
        self.style.background.alpha() > 0.02
    }
    /// Paints a visible box of its own, so its padding is not just empty space.
    pub fn is_surface(&self) -> bool {
        self.fill_shown() || self.border_sides() >= 3 || self.style.shadow
    }
    pub fn stacks_vertically(&self) -> bool {
        match self.style.display.as_str() {
            "block" | "flow-root" | "list-item" => true,
            "flex" | "inline-flex" => self.style.flex_direction.starts_with("column"),
            "grid" | "inline-grid" => true,
            _ => false,
        }
    }
    /// A short CSS-like name for reports, such as `div.review-group`.
    pub fn name(&self) -> String {
        let classes: Vec<&str> = self.class.split_whitespace().collect();
        match classes.as_slice() {
            [] => self.tag.clone(),
            _ => format!("{}.{}", self.tag, classes.join(".")),
        }
    }
}

impl Page {
    /// Shows no text, image or box, so there is nothing to judge.
    pub fn is_blank(&self) -> bool {
        !self
            .els
            .iter()
            .filter(|el| el.shown() && !matches!(el.tag.as_str(), "html" | "body"))
            .any(|el| {
                el.text_rect.is_some()
                    || el.is_replaced()
                    || el.is_surface()
                    || (el.role == "img" && el.name_hint && !el.name_hidden)
            })
    }

    pub fn ancestors(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.els[id].parent, |id| self.els[*id].parent)
    }

    /// The nearest out-of-flow box holding this element; boxes in different
    /// layers may cover each other on purpose.
    pub fn layer(&self, id: usize) -> Option<usize> {
        std::iter::once(id)
            .chain(self.ancestors(id))
            .find(|a| !self.els[*a].in_flow() || self.els[*a].style.position == "sticky")
    }

    /// The nearest ancestor whose content is currently scrolled out of view.
    pub fn pane(&self, id: usize) -> Option<usize> {
        self.ancestors(id).find(|a| {
            let el = &self.els[*a];
            matches!(el.style.overflow_y.as_str(), "auto" | "scroll")
                && self
                    .flow_children(*a)
                    .any(|c| self.els[c].rect.bottom() > el.rect.bottom() + 1.0)
        })
    }

    /// Children that take part in the parent's flow and are painted.
    pub fn flow_children(&self, id: usize) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.els[id]
            .children
            .iter()
            .copied()
            .filter(|child| self.els[*child].paints_in_flow())
    }

    pub fn only_flow_child(&self, id: usize) -> Option<usize> {
        let mut kids = self.flow_children(id);
        let first = kids.next()?;
        kids.next().is_none().then_some(first)
    }

    /// What an element's text and flow children paint, without its own box.
    pub fn content_ink(&self, id: usize) -> Option<Rect> {
        self.flow_children(id)
            .filter_map(|child| self.els[child].ink)
            .chain(self.els[id].text_rect)
            .reduce(Rect::union)
    }

    pub fn siblings(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        self.els[id]
            .parent
            .into_iter()
            .flat_map(|parent| self.flow_children(parent))
    }

    /// The previous or next painted sibling of an in-flow item.
    pub fn neighbour(&self, id: usize, side: Side) -> Option<usize> {
        let el = &self.els[id];
        // Extraction numbers children in DOM order, including hidden ones.
        let children = &self.els[el.parent?].children;
        let at = children.binary_search(&id).ok()?;
        let painted = |s: &usize| self.els[*s].paints_in_flow();
        if side == Side::Top {
            children[..at].iter().copied().rfind(painted)
        } else {
            children[at + 1..].iter().copied().find(painted)
        }
    }

    /// Whether two elements are instances of the same component.
    pub fn alike(&self, a: usize, b: usize) -> bool {
        let (a, b) = (&self.els[a], &self.els[b]);
        if a.tag != b.tag {
            return false;
        }
        if a.class == b.class && !a.class.trim().is_empty() {
            return true;
        }
        let left: Vec<&str> = a.class.split_whitespace().collect();
        let right: Vec<&str> = b.class.split_whitespace().collect();
        if left.is_empty() && right.is_empty() {
            let tag = |c: &usize| &self.els[*c].tag;
            return a.children.iter().map(tag).eq(b.children.iter().map(tag));
        }
        let shared = left.iter().filter(|class| right.contains(class)).count();
        shared * 10 >= left.len().max(right.len()) * 7
    }

    /// Computes paint extents bottom-up. Elements are stored parent before child.
    pub fn compute_ink(&mut self) {
        for id in (0..self.els.len()).rev() {
            let el = &self.els[id];
            if !el.style.visible || el.style.display == "none" {
                continue;
            }
            let mut ink: Option<Rect> = None;
            let mut add = |rect: Rect| {
                if !rect.is_empty() {
                    ink = Some(ink.map_or(rect, |all| all.union(rect)));
                }
            };
            if el.is_surface() || el.is_replaced() {
                add(el.rect);
            }
            if let Some(text) = el.text_rect {
                add(text);
            }
            if el.tag != "svg" {
                for child in &el.children {
                    let child = &self.els[*child];
                    if child.in_flow()
                        && let Some(rect) = child.ink
                    {
                        add(rect);
                    }
                }
            }
            for side in [Side::Top, Side::Bottom] {
                if el.border_shown(side) {
                    let y = if side == Side::Top {
                        el.rect.y
                    } else {
                        el.rect.bottom() - 1.0
                    };
                    add(Rect {
                        y,
                        h: 1.0,
                        ..el.rect
                    });
                }
            }
            if el.style.overflow_x != "visible"
                && let Some(all) = ink
            {
                ink = all.intersect(el.rect);
            }
            self.els[id].ink = ink;
        }
    }
}
