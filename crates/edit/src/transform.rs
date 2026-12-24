//! Moving, resizing, rotating and flipping nodes without flattening them.

use flare_model::kurbo::{Affine, Point, Rect, Size, Vec2};
use flare_model::{Content, Document, Node, NodeId};
use std::sync::Arc;

/// True if a transform only moves and scales along the axes.
fn axis_aligned(a: Affine) -> bool {
    let [_, b, c, _, _, _] = a.as_coeffs();
    b.abs() < 1e-9 && c.abs() < 1e-9
}

/// Gives a node's content the box `new` in place of `old`, both in the node's own coordinates.
/// A box with a negative width or height mirrors the node.
pub(crate) fn resize_local(node: &mut Node, old: Rect, new: (Point, Point)) {
    let (a, b) = new;
    let (mut flip_x, mut flip_y) = (1.0, 1.0);
    if b.x < a.x {
        flip_x = -1.0;
    }
    if b.y < a.y {
        flip_y = -1.0;
    }
    // Where the content's top left goes; mirrored content grows toward negative.
    let origin = a;
    let size = Size::new((b.x - a.x).abs().max(0.01), (b.y - a.y).abs().max(0.01));
    let factor = |new: f64, old: f64| if old > 1e-9 { new / old } else { 1.0 };
    let (kx, ky) = (
        factor(size.width, old.width()),
        factor(size.height, old.height()),
    );
    let place = Affine::translate(origin.to_vec2()) * Affine::scale_non_uniform(flip_x, flip_y);
    let top_left = old.origin().to_vec2();
    // A placeholder or sheet changes its box; its contents are then fitted to it.
    if let Some(holder) = &mut node.holder {
        holder.resize(size.width, size.height);
        node.transform *= Affine::translate(origin.to_vec2()) * Affine::translate(-top_left);
        return;
    }
    match &mut node.content {
        Content::Shape { geometry, .. } => {
            geometry.resize(size);
            // The geometry keeps its own top left corner, wherever that is.
            node.transform = node.transform * place * Affine::translate(-top_left);
        }
        Content::Image { image } => {
            image.width = size.width;
            image.height = size.height;
            node.transform *= place;
        }
        Content::Text { text, .. } => {
            if text.width.is_some() {
                text.width = Some(size.width.max(1.0));
            } else {
                text.size = (text.size * ky).max(1.0);
                text.measured = (text.measured.0 * ky, text.measured.1 * ky);
            }
            node.transform *= place;
        }
        Content::Group { .. }
        | Content::Boolean { .. }
        | Content::Instance { .. }
        | Content::Bitmap { .. } => {
            node.transform = node.transform
                * place
                * Affine::scale_non_uniform(kx, ky)
                * Affine::translate(-top_left);
        }
    }
}

/// Applies a transform given in document coordinates. Plain scaling and moving of an unrotated
/// node changes its size instead of its transform, so line widths and corners stay as drawn.
pub(crate) fn apply_world(document: &mut Document, id: NodeId, by: Affine) {
    let parent = document.parent_transform(id);
    if parent.determinant().abs() < 1e-12 {
        return;
    }
    let local = parent.inverse() * by * parent;
    document.update(id, |node| {
        let [sx, _, _, sy, dx, dy] = local.as_coeffs();
        let scales = (sx - 1.0).abs() > 1e-9 || (sy - 1.0).abs() > 1e-9;
        let resizable = scales
            && sx > 0.0
            && sy > 0.0
            && axis_aligned(local)
            && axis_aligned(node.transform)
            && node.transform.as_coeffs()[0] > 0.0
            && node.transform.as_coeffs()[3] > 0.0
            && (node.holder.is_some()
                || matches!(node.content, Content::Shape { .. } | Content::Image { .. }));
        match node.local_box().filter(|_| resizable) {
            Some(old) => {
                let [a, _, _, d, e, f] = node.transform.as_coeffs();
                // The new top left in the parent, brought back into the node's coordinates.
                let corner = node.transform * old.origin();
                let moved = Point::new(corner.x * sx + dx, corner.y * sy + dy);
                let origin = Point::new((moved.x - e) / a, (moved.y - f) / d);
                let size = Vec2::new(old.width() * sx, old.height() * sy);
                resize_local(node, old, (origin, origin + size));
            }
            None => node.transform = local * node.transform,
        }
    });
}

/// Moves nodes by a distance in document coordinates.
pub(crate) fn translate(document: &mut Document, ids: &[NodeId], by: Vec2) {
    for &id in ids {
        apply_world(document, id, Affine::translate(by));
    }
}

/// Folds a group's placement and opacity into a child that is leaving it.
pub(crate) fn lift(group: &Node, child: &Arc<Node>) -> Arc<Node> {
    let mut node = child.as_ref().clone();
    node.transform = group.transform * node.transform;
    node.opacity *= group.opacity;
    node.visible &= group.visible;
    node.locked |= group.locked;
    Arc::new(node)
}
