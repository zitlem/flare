//! Tweening: the steps between instances of one symbol, placed side by side or one to a state.

use crate::Session;
use flare_model::kurbo::{Affine, Point};
use flare_model::{Content, Effect, MAX_STATES, Node, NodeId};
use serde_json::Value;
use std::sync::Arc;

/// Most steps between two instances.
const MOST_STEPS: u32 = 100;

/// A placement taken apart, about a fixed point of the object.
struct Placement {
    at: Point,
    angle: f64,
    shear: f64,
    x: f64,
    y: f64,
}

fn apart(transform: Affine, middle: Point) -> Placement {
    let [a, b, c, d, ..] = transform.as_coeffs();
    let x = a.hypot(b).max(1e-9);
    let angle = b.atan2(a);
    let shear = (a * c + b * d) / x;
    let y = (a * d - b * c) / x;
    Placement {
        at: transform * middle,
        angle,
        shear,
        x,
        y,
    }
}

fn together(p: &Placement, middle: Point) -> Affine {
    let (sin, cos) = p.angle.sin_cos();
    let turn = Affine::new([cos, sin, -sin, cos, 0.0, 0.0]);
    let stretch = Affine::new([p.x, 0.0, p.shear, p.y, 0.0, 0.0]);
    let linear = turn * stretch;
    Affine::translate(p.at - linear * middle) * linear
}

/// Numbers part of the way from one value to another; anything else comes from the first.
fn between(a: &Value, b: &Value, t: f64) -> Value {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (Some(from), Some(to)) = (x.as_f64(), y.as_f64()) else {
                return a.clone();
            };
            let v = from + (to - from) * t;
            // Whole numbers, such as color channels, stay whole.
            if x.is_u64() && y.is_u64() {
                Value::from(v.round().max(0.0) as u64)
            } else {
                Value::from(v)
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            Value::Array(x.iter().zip(y).map(|(a, b)| between(a, b, t)).collect())
        }
        (Value::Object(x), Value::Object(y)) => Value::Object(
            x.iter()
                .map(|(k, v)| (k.clone(), y.get(k).map_or(v.clone(), |w| between(v, w, t))))
                .collect(),
        ),
        _ => a.clone(),
    }
}

/// Effects part of the way, where both ends have the same ones in the same order.
fn effects(a: &[Effect], b: &[Effect], t: f64) -> Vec<Effect> {
    let same = a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| std::mem::discriminant(x) == std::mem::discriminant(y));
    if !same {
        return a.to_vec();
    }
    a.iter()
        .zip(b)
        .map(|(x, y)| {
            let mixed = serde_json::to_value(x)
                .ok()
                .zip(serde_json::to_value(y).ok())
                .and_then(|(x, y)| serde_json::from_value(between(&x, &y, t)).ok());
            mixed.unwrap_or_else(|| x.clone())
        })
        .collect()
}

/// The instance `t` of the way from `a` to `b`.
fn step(a: &Node, b: &Node, middle: Point, t: f64) -> Node {
    let (from, to) = (apart(a.transform, middle), apart(b.transform, middle));
    // The short way round.
    let mut turn = to.angle - from.angle;
    turn -= (turn / std::f64::consts::TAU).round() * std::f64::consts::TAU;
    let lerp = |x: f64, y: f64| x + (y - x) * t;
    let placed = Placement {
        at: from.at + (to.at - from.at) * t,
        angle: from.angle + turn * t,
        shear: lerp(from.shear, to.shear),
        x: lerp(from.x, to.x),
        y: lerp(from.y, to.y),
    };
    let mut node = a.clone();
    node.transform = together(&placed, middle);
    node.opacity = lerp(a.opacity, b.opacity);
    node.effects = effects(&a.effects, &b.effects, t);
    node
}

impl Session {
    /// Makes `steps` instances between each pair of the selected ones, and with `to_states`
    /// gives every instance a state of its own.
    pub(crate) fn tween(&mut self, steps: u32, to_states: bool) {
        let ids = self.ordered();
        let steps = steps.min(MOST_STEPS);
        let nodes: Vec<Node> = ids
            .iter()
            .filter_map(|&id| {
                let mut node = self.document.node(id)?.clone();
                node.transform = self.document.world_transform(id);
                Some(node)
            })
            .collect();
        let symbol = |n: &Node| match n.content {
            Content::Instance { symbol, .. } => Some(symbol),
            _ => None,
        };
        let Some(first) = nodes.first().and_then(symbol) else {
            return;
        };
        if nodes.len() < 2 || nodes.iter().any(|n| symbol(n) != Some(first)) {
            return;
        }
        let middle = nodes[0].local_box().map_or(Point::ORIGIN, |b| b.center());
        let total = nodes.len() + (nodes.len() - 1) * steps as usize;
        if to_states && self.document.state_index() + total > MAX_STATES {
            return;
        }
        let Some(&front) = ids.last() else {
            return;
        };
        let Some(parent) = self.document.parent_of(front) else {
            return;
        };
        let to_parent = self.document.parent_transform(front);
        if to_parent.determinant().abs() < 1e-12 {
            return;
        }
        let mut all = Vec::with_capacity(total);
        for pair in nodes.windows(2) {
            all.push(pair[0].clone());
            for i in 1..=steps {
                let t = f64::from(i) / f64::from(steps + 1);
                all.push(step(&pair[0], &pair[1], middle, t));
            }
        }
        all.extend(nodes.last().cloned());
        self.edit("Tween instances", |s| {
            // Where the group they go into is, by position, so it can be found in copies.
            let mut place = Vec::new();
            let Some(path) = s.document.path_to(parent) else {
                return false;
            };
            let mut above = None;
            for id in path {
                let Some(at) = s.document.children(above).iter().position(|n| n.id == id) else {
                    return false;
                };
                place.push(at);
                above = Some(id);
            }
            for &id in &ids {
                s.document.remove(id);
            }
            let into = |s: &mut Session, node: Node| -> Option<NodeId> {
                let mut group = None;
                for &at in &place {
                    group = Some(s.document.children(group).get(at)?.id);
                }
                let mut copy = s.document.duplicate(&node);
                copy.transform = to_parent.inverse() * copy.transform;
                let id = copy.id;
                s.document.insert(group, None, Arc::new(copy));
                Some(id)
            };
            if !to_states {
                s.selection = all.into_iter().filter_map(|n| into(s, n)).collect();
                return true;
            }
            let start = s.document.state_index();
            // Every new state starts as a copy of this one without the instances.
            for _ in 1..total {
                s.document.go_to_state(start);
                s.document.add_state();
            }
            for (k, node) in all.into_iter().enumerate() {
                s.document.go_to_state(start + k);
                into(s, node);
            }
            s.document.go_to_state(start);
            s.selection.clear();
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_placement_comes_back_together() {
        let middle = Point::new(3.0, 4.0);
        let t = Affine::translate((10.0, 20.0))
            * Affine::rotate(0.7)
            * Affine::skew(0.2, 0.0)
            * Affine::scale_non_uniform(2.0, -0.5);
        let back = together(&apart(t, middle), middle);
        for (a, b) in back.as_coeffs().iter().zip(t.as_coeffs()) {
            assert!((a - b).abs() < 1e-9);
        }
    }
}
