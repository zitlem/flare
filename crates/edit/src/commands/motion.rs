//! Ready-made motion: frames made by moving what is selected a little further in each.

use super::*;

/// The frames made for a page that had one, and how long each shows.
const FRAMES: usize = 12;
const DELAY: u32 = 80;

/// Where a node sits, as places among its parents' children: the same in a copied frame,
/// where the numbers differ.
fn place_of(document: &Document, id: NodeId) -> Option<Vec<usize>> {
    let mut parent = None;
    let mut out = Vec::new();
    for step in document.path_to(id)? {
        out.push(
            document
                .children(parent)
                .iter()
                .position(|n| n.id == step)?,
        );
        parent = Some(step);
    }
    Some(out)
}

fn node_at(document: &Document, place: &[usize]) -> Option<NodeId> {
    let mut parent = None;
    for &index in place {
        parent = Some(document.children(parent).get(index)?.id);
    }
    parent
}

impl Session {
    /// Moves the selection through a motion over the page's frames, making them first if
    /// there is only one.
    pub(super) fn animate(&mut self, motion: Motion) {
        self.cancel();
        self.finish_pen();
        self.edit("Animate", |s| {
            let places: Vec<Vec<usize>> = s
                .ordered()
                .into_iter()
                .filter_map(|id| place_of(&s.document, id))
                .collect();
            if places.is_empty() {
                return false;
            }
            if s.document.state_count() == 1 {
                for _ in 1..FRAMES {
                    s.document.add_state();
                }
                s.document.set_all_delays(DELAY);
            }
            let count = s.document.state_count();
            for i in 0..count {
                s.document.go_to_state(i);
                // Round and round, for motions that end where they began.
                let turn = i as f64 / count as f64;
                // From the start to the end, for those that arrive.
                let way = i as f64 / (count.max(2) - 1) as f64;
                for place in &places {
                    let Some(id) = node_at(&s.document, place) else {
                        continue;
                    };
                    let Some(area) = s.document.world_bounds(id) else {
                        continue;
                    };
                    let around = |point: Point, by: Affine| {
                        Affine::translate(point.to_vec2())
                            * by
                            * Affine::translate(-point.to_vec2())
                    };
                    let swing = (turn * std::f64::consts::TAU).sin();
                    let by = match motion {
                        Motion::Bounce => Affine::translate((
                            0.0,
                            -area.height() * 0.4 * (turn * std::f64::consts::PI).sin(),
                        )),
                        Motion::Sway => around(
                            Point::new(area.center().x, area.y1),
                            Affine::rotate(8f64.to_radians() * swing),
                        ),
                        Motion::Spin => {
                            around(area.center(), Affine::rotate(turn * std::f64::consts::TAU))
                        }
                        Motion::Pulse => around(area.center(), Affine::scale(1.0 + 0.12 * swing)),
                        // Starts just off the left edge and slows into place.
                        Motion::FlyIn => {
                            Affine::translate((-area.x1.max(0.0) * (1.0 - way).powi(2), 0.0))
                        }
                        Motion::Fade => {
                            s.document.update(id, |node| node.opacity *= way);
                            continue;
                        }
                    };
                    apply_world(&mut s.document, id, by);
                }
            }
            s.document.go_to_state(0);
            s.selection = places
                .iter()
                .filter_map(|place| node_at(&s.document, place))
                .collect();
            s.scope = None;
            true
        });
    }
}
