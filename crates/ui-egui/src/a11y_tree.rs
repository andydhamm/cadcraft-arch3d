//! The AccessKit tree of the last painted frame, for `ui.elements` and the guide replay.
//!
//! egui builds an AccessKit tree of every widget it shows (the tree a screen reader reads and the
//! guide tests query through egui_kittest). [`TreeCapture`] is an egui plugin that keeps a copy of
//! the last frame's tree while something asks for it (the control port, the agent link, a replay),
//! and keeps AccessKit on meanwhile: eframe turns it off when a screen reader goes away. With
//! nothing asking, no tree is built or kept.
//!
//! Queries go through kittest's own matching ([`kittest::Queryable`]), the code the guide test
//! uses, so a label found in the test is found in the window by the same rules: an exact label,
//! the value for a `Role::Label` node, labels of labelled nodes left out, tree order.

use egui::accesskit::{self, Role, TreeUpdate};
use kittest::{AccessKitNode, NodeT, Queryable};

/// A node of the captured tree, for kittest's queries.
#[derive(Clone)]
struct TreeNode<'t>(AccessKitNode<'t>);

impl std::fmt::Debug for TreeNode<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("TreeNode").field(&self.0.locate().0).finish()
    }
}

impl<'t> NodeT<'t> for TreeNode<'t> {
    fn accesskit_node(&self) -> AccessKitNode<'t> {
        self.0
    }

    fn new_related(&self, child: AccessKitNode<'t>) -> Self {
        Self(child)
    }
}

/// One widget of the tree as `ui.elements` reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// The egui id (AccessKit node ids are egui id values).
    pub id: u64,
    pub role: String,
    /// The label as kittest matches it: the value of a `Role::Label` node, else its label.
    pub label: String,
    pub value: Option<String>,
    /// In points.
    pub rect: egui::Rect,
    pub enabled: bool,
    pub selected: Option<bool>,
}

/// The plugin that keeps the last frame's tree.
#[derive(Default)]
pub struct TreeCapture {
    /// Asked for by the app itself (control port, agent link, replay), each frame.
    by_app: bool,
    /// Asked for by a caller of [`want`] (a test, a host).
    by_caller: bool,
    last: Option<TreeUpdate>,
    pixels_per_point: f32,
}

impl TreeCapture {
    fn wanted(&self) -> bool {
        self.by_app || self.by_caller
    }
}

impl egui::Plugin for TreeCapture {
    fn debug_name(&self) -> &'static str {
        "cadcraft-a11y-tree"
    }

    fn input_hook(&mut self, ctx: &egui::Context, _input: &mut egui::RawInput) {
        if self.wanted() {
            ctx.enable_accesskit();
        }
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        if !self.wanted() {
            self.last = None;
            return;
        }
        // A clone: the platform adapter (and kittest, in tests) still get the frame's update.
        if let Some(update) = &output.platform_output.accesskit_update {
            self.last = Some(update.clone());
            self.pixels_per_point = ctx.pixels_per_point();
        }
    }
}

fn set(ctx: &egui::Context, wanted: bool, by_app: bool) {
    if ctx.plugin_opt::<TreeCapture>().is_none() {
        if !wanted {
            return;
        }
        ctx.add_plugin(TreeCapture::default());
    }
    let newly = ctx.with_plugin(|p: &mut TreeCapture| {
        let before = p.wanted();
        if by_app {
            p.by_app = wanted;
        } else {
            p.by_caller = wanted;
        }
        if !p.wanted() {
            p.last = None;
        }
        p.wanted() && !before
    });
    if newly == Some(true) {
        // The tree is built from the next pass on.
        ctx.enable_accesskit();
        ctx.request_repaint();
    }
}

/// Keep (or stop keeping) the tree of every frame from now on, whatever the app itself needs.
/// Installs the plugin the first time.
pub fn want(ctx: &egui::Context, wanted: bool) {
    set(ctx, wanted, false);
}

/// The app's own need, set every frame ([`crate::CadApp::logic`]).
pub(crate) fn want_for_app(ctx: &egui::Context, wanted: bool) {
    set(ctx, wanted, true);
}

/// Whether the tree of the last frame is kept.
pub fn is_wanted(ctx: &egui::Context) -> bool {
    ctx.plugin_opt::<TreeCapture>().is_some() && ctx.with_plugin(|p: &mut TreeCapture| p.wanted()).unwrap_or(false)
}

/// The last frame's tree and its points-per-pixel, if one is kept.
fn last(ctx: &egui::Context) -> Option<(TreeUpdate, f32)> {
    ctx.plugin_opt::<TreeCapture>()?;
    ctx.with_plugin(|p: &mut TreeCapture| p.last.clone().map(|u| (u, p.pixels_per_point.max(f32::MIN_POSITIVE))))?
}

/// The id of the focused node of the last frame (the tree root when nothing is focused).
pub fn focus(ctx: &egui::Context) -> Option<u64> {
    last(ctx).map(|(u, _)| u.focus.0)
}

/// The role as `ui.elements` names it: AccessKit's, first letter in lower case (`button`,
/// `textInput`, `spinButton`).
pub fn role_name(role: Role) -> String {
    let name = format!("{role:?}");
    let mut chars = name.chars();
    chars.next().map(|c| c.to_ascii_lowercase().to_string() + chars.as_str()).unwrap_or_default()
}

fn element(node: &AccessKitNode<'_>, ppp: f32) -> Option<Element> {
    let bounds = node.bounding_box()?;
    let rect = egui::Rect::from_min_max(
        egui::pos2(bounds.x0 as f32 / ppp, bounds.y0 as f32 / ppp),
        egui::pos2(bounds.x1 as f32 / ppp, bounds.y1 as f32 / ppp),
    );
    let label = if node.role() == Role::Label { node.value() } else { node.label() };
    Some(Element {
        id: node.locate().0.0,
        role: role_name(node.role()),
        label: label.unwrap_or_default().chars().take(512).collect(),
        value: node.value().map(|v| v.chars().take(512).collect()),
        rect,
        enabled: !node.is_disabled(),
        selected: node.is_selected(),
    })
}

/// The elements of `update` (pixels per point `ppp`) labelled exactly `label`, in tree order, by
/// kittest's rules; every element with bounds when `label` is `None`. At most `limit`.
pub fn elements_of(update: TreeUpdate, ppp: f32, label: Option<&str>, limit: usize) -> Vec<Element> {
    let state = kittest::State::new(update);
    let root = TreeNode(state.root());
    let nodes: Vec<TreeNode<'_>> = match label {
        Some(label) => root.query_all_by_label(label).collect(),
        None => root.children_recursive().collect(),
    };
    nodes.iter().filter_map(|n| element(&n.0, ppp)).take(limit).collect()
}

/// [`elements_of`] the last frame's tree; empty when none is kept.
pub fn elements(ctx: &egui::Context, label: Option<&str>, limit: usize) -> Vec<Element> {
    last(ctx).map(|(update, ppp)| elements_of(update, ppp, label, limit)).unwrap_or_default()
}

/// The rects of the widgets labelled `label` in the last frame, in tree order.
pub fn labelled(ctx: &egui::Context, label: &str) -> Vec<egui::Rect> {
    elements(ctx, Some(label), usize::MAX).into_iter().map(|e| e.rect).collect()
}

/// The label of the widget with id `id` in the last frame, if it has a node.
pub fn label_of(ctx: &egui::Context, id: egui::Id) -> Option<(String, String)> {
    let (update, _) = last(ctx)?;
    let state = kittest::State::new(update);
    let root = TreeNode(state.root());
    let wanted = accesskit::NodeId(id.value());
    let found = std::iter::once(root.clone()).chain(root.children_recursive()).find(|n| n.0.locate().0 == wanted)?;
    let label = if found.0.role() == Role::Label { found.0.value() } else { found.0.label() };
    Some((label.unwrap_or_default(), role_name(found.0.role())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(role: Role, label: Option<&str>, value: Option<&str>, rect: [f64; 4], children: &[u64]) -> accesskit::Node {
        let mut n = accesskit::Node::new(role);
        if let Some(l) = label {
            n.set_label(l);
        }
        if let Some(v) = value {
            n.set_value(v);
        }
        n.set_bounds(accesskit::Rect { x0: rect[0], y0: rect[1], x1: rect[2], y1: rect[3] });
        n.set_children(children.iter().map(|c| accesskit::NodeId(*c)).collect::<Vec<_>>());
        n
    }

    fn tree() -> TreeUpdate {
        TreeUpdate {
            nodes: vec![
                (accesskit::NodeId(1), node(Role::Window, None, None, [0.0, 0.0, 200.0, 100.0], &[2, 3, 4])),
                (accesskit::NodeId(2), node(Role::Button, Some("Save"), None, [10.0, 10.0, 50.0, 30.0], &[])),
                (accesskit::NodeId(3), node(Role::Label, None, Some("Save"), [60.0, 10.0, 90.0, 30.0], &[])),
                (accesskit::NodeId(4), node(Role::Tab, Some("Library"), None, [100.0, 0.0, 140.0, 20.0], &[])),
            ],
            tree: Some(accesskit::TreeInfo::new(accesskit::NodeId(1))),
            tree_id: accesskit::TreeId::ROOT,
            focus: accesskit::NodeId(1),
        }
    }

    #[test]
    fn a_label_matches_a_button_and_a_label_nodes_value_in_tree_order() {
        let found = elements_of(tree(), 2.0, Some("Save"), 16);
        assert_eq!(found.iter().map(|e| e.id).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(found[0].role, "button");
        // Bounds are physical pixels: points are half of them at 2 pixels per point.
        assert!(found[0].rect.width() < 40.0 && found[0].rect.left() >= 5.0 - f32::EPSILON);
    }

    #[test]
    fn a_label_matches_only_exactly() {
        assert!(elements_of(tree(), 1.0, Some("Sav"), 16).is_empty());
        assert!(elements_of(tree(), 1.0, Some("save"), 16).is_empty());
    }

    #[test]
    fn without_a_label_every_node_below_the_root_is_listed_up_to_the_limit() {
        assert_eq!(elements_of(tree(), 1.0, None, 16).len(), 3);
        assert_eq!(elements_of(tree(), 1.0, None, 2).len(), 2);
    }

    #[test]
    fn roles_are_named_with_a_lower_case_first_letter() {
        assert_eq!(role_name(Role::TextInput), "textInput");
        assert_eq!(role_name(Role::Tab), "tab");
    }
}
