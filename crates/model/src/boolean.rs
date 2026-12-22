//! Shapes combined into one outline. The originals are kept, so they can still be edited.

use crate::{Content, Node};
use kurbo::{Affine, BezPath, PathEl};
use linesweeper::{BinaryOp, FillRule, binary_op};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};

/// How shapes are combined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoolOp {
    /// Everything covered by any of them.
    Union,
    /// The back one with the others cut out of it.
    Subtract,
    /// Only what all of them cover.
    Intersect,
    /// What an odd number of them cover.
    Exclude,
}

/// The computed outline, kept until something inside changes. It is never saved and does not
/// take part in comparing nodes.
#[derive(Debug, Clone, Default)]
pub struct Cache(OnceLock<BezPath>);

impl PartialEq for Cache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Cache {
    pub(crate) fn get(&self, op: BoolOp, children: &[Arc<Node>]) -> &BezPath {
        self.0.get_or_init(|| combine(op, children))
    }
}

/// Combines two outlines; open runs are closed first.
pub fn combine_paths(a: &BezPath, b: &BezPath, op: BoolOp) -> BezPath {
    let op = match op {
        BoolOp::Union => BinaryOp::Union,
        BoolOp::Subtract => BinaryOp::Difference,
        BoolOp::Intersect => BinaryOp::Intersection,
        BoolOp::Exclude => BinaryOp::Xor,
    };
    pair(&closed(a), &closed(b), op)
}

/// Closes every run, which combining needs.
fn closed(path: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    let mut open = false;
    for &element in path.elements() {
        if matches!(element, PathEl::MoveTo(_)) && open {
            out.close_path();
        }
        open = !matches!(element, PathEl::ClosePath | PathEl::MoveTo(_));
        out.push(element);
    }
    if open {
        out.close_path();
    }
    out
}

fn pair(a: &BezPath, b: &BezPath, op: BinaryOp) -> BezPath {
    if a.elements().is_empty() {
        return match op {
            BinaryOp::Union | BinaryOp::Xor => b.clone(),
            _ => BezPath::new(),
        };
    }
    if b.elements().is_empty() {
        return match op {
            BinaryOp::Intersection => BezPath::new(),
            _ => a.clone(),
        };
    }
    match binary_op(a, b, FillRule::NonZero, op) {
        Ok(result) => {
            let mut out = BezPath::new();
            for contour in result.contours() {
                out.extend(contour.path.elements().iter().copied());
            }
            out
        }
        // Only numbers that are not finite are refused.
        Err(_) => BezPath::new(),
    }
}

/// A node's covered area, in its parent's coordinates.
fn area(node: &Node) -> BezPath {
    let outline = match &node.content {
        Content::Group { children, .. } => combine(BoolOp::Union, children),
        _ => node.outline().map_or_else(BezPath::new, |p| closed(&p)),
    };
    node.transform * outline
}

fn combine(op: BoolOp, children: &[Arc<Node>]) -> BezPath {
    let mut areas = children
        .iter()
        .filter(|c| c.visible)
        .map(|c| area(c))
        .filter(|a| !a.elements().is_empty());
    let Some(first) = areas.next() else {
        return BezPath::new();
    };
    let op = match op {
        BoolOp::Union => BinaryOp::Union,
        BoolOp::Subtract => BinaryOp::Difference,
        BoolOp::Intersect => BinaryOp::Intersection,
        BoolOp::Exclude => BinaryOp::Xor,
    };
    let result = areas.fold(first, |a, b| pair(&a, &b, op));
    Affine::IDENTITY * result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Geometry, Paint, Style};
    use kurbo::{Point, Shape as _};

    fn square(id: u64, x: f64, y: f64, side: f64) -> Arc<Node> {
        let geometry = Geometry::Rect {
            width: side,
            height: side,
            radius: 0.0,
        };
        let style = Style {
            fill: Some(Paint::solid(Color::BLACK)),
            stroke: None,
        };
        let mut node = Node::new(id, "s", Content::shape(geometry, style));
        node.transform = Affine::translate((x, y));
        Arc::new(node)
    }

    fn covers(path: &BezPath, x: f64, y: f64) -> bool {
        path.winding(Point::new(x, y)) != 0
    }

    #[test]
    fn each_operation_covers_the_right_parts() {
        // Two overlapping squares, and one inside the first to make a hole.
        let two = [square(1, 0.0, 0.0, 10.0), square(2, 5.0, 5.0, 10.0)];
        let nested = [square(1, 0.0, 0.0, 10.0), square(2, 3.0, 3.0, 4.0)];
        let (a, both, b) = ((2.0, 2.0), (7.0, 7.0), (12.0, 12.0));
        for (op, expected) in [
            (BoolOp::Union, [true, true, true]),
            (BoolOp::Subtract, [true, false, false]),
            (BoolOp::Intersect, [false, true, false]),
            (BoolOp::Exclude, [true, false, true]),
        ] {
            let path = combine(op, &two);
            let found = [a, both, b].map(|(x, y)| covers(&path, x, y));
            assert_eq!(found, expected, "{op:?}");
        }
        let ring = combine(BoolOp::Subtract, &nested);
        assert!(covers(&ring, 1.0, 1.0));
        assert!(
            !covers(&ring, 5.0, 5.0),
            "the hole stays empty when filling"
        );
    }
}
