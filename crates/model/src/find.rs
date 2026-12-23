//! Find and Replace over words, fonts, colors and links.

use crate::{Color, Content, Document, Effect, Node, NodeId, Paint, Style, TextSpec};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchKind {
    /// Words in text objects.
    Text,
    /// Font families.
    Font,
    /// Fill, line, text and effect colors, written `#rrggbb`.
    Color,
    /// The links of slices and hotspots.
    Link,
}

/// One Find or Replace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    /// What is looked for.
    pub kind: SearchKind,
    /// The words, font, color or link to find.
    pub find: String,
    /// What to put in its place.
    #[serde(default)]
    pub replace: String,
    /// Capitals matter.
    #[serde(default)]
    pub match_case: bool,
    /// Only whole words, or whole links.
    #[serde(default)]
    pub whole_word: bool,
}

fn color_of(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

impl Search {
    /// The text with every match replaced, and how many there were.
    pub fn replaced(&self, text: &str) -> (String, usize) {
        let same = |a: char, b: char| {
            a == b || (!self.match_case && a.to_lowercase().eq(b.to_lowercase()))
        };
        let needle: Vec<char> = self.find.chars().collect();
        let hay: Vec<char> = text.chars().collect();
        if needle.is_empty() {
            return (text.into(), 0);
        }
        let word = |i: usize| hay.get(i).is_some_and(|c| c.is_alphanumeric());
        let mut out = String::new();
        let (mut i, mut found) = (0, 0);
        while i < hay.len() {
            let end = i + needle.len();
            let matches = end <= hay.len()
                && hay[i..end].iter().zip(&needle).all(|(&a, &b)| same(a, b))
                && (!self.whole_word || (!(i > 0 && word(i - 1)) && !word(end)));
            if matches {
                out.push_str(&self.replace);
                found += 1;
                i = end;
            } else {
                out.push(hay[i]);
                i += 1;
            }
        }
        (out, found)
    }

    fn font(&self, name: &mut String) -> usize {
        if !name.eq_ignore_ascii_case(&self.find) || self.replace.is_empty() {
            return 0;
        }
        name.clone_from(&self.replace);
        1
    }

    fn color(&self, color: &mut Color) -> usize {
        let (Some(find), Some(replace)) = (color_of(&self.find), color_of(&self.replace)) else {
            return 0;
        };
        let [r, g, b, a] = color.0;
        if [r, g, b] != find {
            return 0;
        }
        // How see-through it is stays.
        *color = Color([replace[0], replace[1], replace[2], a]);
        1
    }

    fn style(&self, style: &mut Style) -> usize {
        let paint = |paint: &mut Paint| match paint {
            Paint::Solid { color } => self.color(color),
            other => other
                .stops_mut()
                .into_iter()
                .flatten()
                .map(|s| self.color(&mut s.color))
                .sum(),
        };
        style.fill.as_mut().map_or(0, paint)
            + style.stroke.as_mut().map_or(0, |s| paint(&mut s.paint))
    }

    fn text(&self, spec: &mut TextSpec) -> usize {
        match self.kind {
            SearchKind::Text => {
                let (text, found) = self.replaced(&spec.text);
                if found > 0 {
                    // Parts keep their styles where their words did not change.
                    spec.retype(text);
                }
                found
            }
            SearchKind::Font => {
                let mut found = self.font(&mut spec.font);
                for run in &mut spec.runs {
                    if let Some(font) = &mut run.style.font {
                        found += self.font(font);
                    }
                }
                found
            }
            SearchKind::Color => spec
                .runs
                .iter_mut()
                .filter_map(|r| r.style.color.as_mut())
                .map(|c| self.color(c))
                .sum(),
            SearchKind::Link => 0,
        }
    }

    /// Replaces within one node, not its children, and says how much.
    pub fn apply(&self, node: &mut Node) -> usize {
        let mut found = 0;
        if let Content::Text { text, .. } = &mut node.content {
            found += self.text(text);
            if found > 0 && self.kind == SearchKind::Text {
                node.name = text
                    .text
                    .lines()
                    .next()
                    .unwrap_or("Text")
                    .chars()
                    .take(30)
                    .collect();
            }
        }
        if self.kind == SearchKind::Color {
            if let Some(style) = node.style_mut() {
                found += self.style(style);
            }
            for effect in &mut node.effects {
                found += match effect {
                    Effect::Shadow { color, .. }
                    | Effect::Glow { color, .. }
                    | Effect::InnerShadow { color, .. }
                    | Effect::OuterBevel { color, .. }
                    | Effect::SolidShadow { color, .. }
                    | Effect::Outline { color, .. }
                    | Effect::ColorFill { color, .. }
                    | Effect::Satin { color, .. } => self.color(color),
                    _ => 0,
                };
            }
        }
        found
    }

    /// Whether a node holds what is looked for.
    pub fn matches(&self, node: &Node) -> bool {
        // Replacing something with itself changes nothing, so it only counts.
        let probe = Search {
            replace: match self.kind {
                SearchKind::Color => self.find.clone(),
                _ => format!("{}\u{1}", self.find),
            },
            ..self.clone()
        };
        probe.apply(&mut node.clone()) > 0
    }
}

fn walk(nodes: &mut [Arc<Node>], search: &Search, only: Option<&[NodeId]>, found: &mut usize) {
    for node in nodes {
        let chosen = only.is_none_or(|ids| ids.contains(&node.id));
        // Look first, so that untouched parts stay shared with earlier versions.
        let changes = chosen && search.matches(node);
        let below = !node.children().is_empty();
        if !changes && !below {
            continue;
        }
        let node = Arc::make_mut(node);
        if changes {
            *found += search.apply(node);
        }
        // Everything inside a chosen group is chosen.
        let only = if chosen { None } else { only };
        if let Some(children) = node.children_mut() {
            walk(children, search, only, found);
        }
    }
}

impl Document {
    /// Replaces on every page and state, or only within the objects given, and returns how
    /// many places changed.
    pub fn replace_all(&mut self, search: &Search, only: Option<&[NodeId]>) -> usize {
        let mut found = 0;
        if search.kind == SearchKind::Link {
            if only.is_none() {
                for slice in self.every_slices_mut() {
                    let (link, count) = search.replaced(&slice.link);
                    slice.link = link;
                    found += count;
                }
            }
            return found;
        }
        for layers in self.every_layers_mut() {
            walk(layers, search, only, &mut found);
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(find: &str, replace: &str, match_case: bool, whole_word: bool) -> Search {
        Search {
            kind: SearchKind::Text,
            find: find.into(),
            replace: replace.into(),
            match_case,
            whole_word,
        }
    }

    #[test]
    fn words_are_found_by_case_and_whole_word() {
        let text = "Cat concat CAT";
        assert_eq!(
            search("cat", "dog", false, false).replaced(text),
            ("dog condog dog".into(), 3)
        );
        assert_eq!(
            search("cat", "dog", false, true).replaced(text),
            ("dog concat dog".into(), 2)
        );
        assert_eq!(search("cat", "dog", true, false).replaced(text).1, 1);
        assert_eq!(search("Ёж", "ёж", false, false).replaced("ёж ЁЖ").1, 2);
        assert_eq!(search("", "x", false, false).replaced(text).1, 0);
    }
}
