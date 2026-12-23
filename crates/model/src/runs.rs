//! Parts of a text styled differently from the rest of it.

use crate::{Color, TextSpec};
use serde::{Deserialize, Serialize};

/// Longest text whose parts can be styled, in characters.
const MOST: usize = 20_000;

/// What differs from the text object's own style. `None` follows the object.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RunStyle {
    /// Font family name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Weight, 100 to 900.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    /// Slanted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Size in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// Fill color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// A line under the letters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    /// Extra space after each of these letters, in pixels (kerning).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kern: Option<f64>,
}

impl RunStyle {
    /// Takes every value `change` has, keeping the others.
    fn merge(&mut self, change: &RunStyle) {
        self.font = change.font.clone().or(self.font.take());
        self.weight = change.weight.or(self.weight);
        self.italic = change.italic.or(self.italic);
        self.size = change.size.or(self.size);
        self.color = change.color.or(self.color);
        self.underline = change.underline.or(self.underline);
        self.kern = change.kern.or(self.kern);
    }
}

/// A styled stretch of characters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextRun {
    /// First character, counting characters rather than bytes.
    pub start: usize,
    /// The character after the last.
    pub end: usize,
    /// How it differs.
    pub style: RunStyle,
}

impl TextSpec {
    /// The style of every character.
    pub fn character_styles(&self) -> Vec<RunStyle> {
        let mut styles = vec![RunStyle::default(); self.text.chars().count().min(MOST)];
        for run in &self.runs {
            let end = run.end.min(styles.len());
            for style in styles.iter_mut().take(end).skip(run.start) {
                *style = run.style.clone();
            }
        }
        styles
    }

    fn set_character_styles(&mut self, styles: &[RunStyle]) {
        self.runs.clear();
        for (i, style) in styles.iter().enumerate() {
            if *style == RunStyle::default() {
                continue;
            }
            match self.runs.last_mut() {
                Some(run) if run.end == i && run.style == *style => run.end += 1,
                _ => self.runs.push(TextRun {
                    start: i,
                    end: i + 1,
                    style: style.clone(),
                }),
            }
        }
    }

    /// Changes the style of the characters from `start` up to `end`.
    pub fn restyle(&mut self, start: usize, end: usize, change: &RunStyle) {
        let mut styles = self.character_styles();
        let end = end.min(styles.len());
        for style in styles.iter_mut().take(end).skip(start) {
            style.merge(change);
        }
        self.set_character_styles(&styles);
    }

    /// Makes those characters follow the object's own style again.
    pub fn unstyle(&mut self, start: usize, end: usize) {
        let mut styles = self.character_styles();
        let end = end.min(styles.len());
        for style in styles.iter_mut().take(end).skip(start) {
            *style = RunStyle::default();
        }
        self.set_character_styles(&styles);
    }

    /// Drops what parts say about something now set for the whole text.
    pub fn override_runs(&mut self, clear: impl Fn(&mut RunStyle)) {
        let mut styles = self.character_styles();
        styles.iter_mut().for_each(clear);
        self.set_character_styles(&styles);
    }

    /// Replaces the characters, keeping the styles of those that stay. What is typed takes the
    /// style of the character before it.
    pub fn retype(&mut self, text: String) {
        if self.runs.is_empty() {
            self.text = text;
            return;
        }
        let old: Vec<char> = self.text.chars().collect();
        let new: Vec<char> = text.chars().take(MOST).collect();
        let styles = self.character_styles();
        let old = &old[..styles.len()];
        let before = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let room = old.len().min(new.len()) - before;
        let after = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(room)
            .take_while(|(a, b)| a == b)
            .count();
        let typed = styles
            .get(before.saturating_sub(1))
            .cloned()
            .unwrap_or_default();
        let mut kept = styles[..before].to_vec();
        kept.resize(new.len() - after, typed);
        kept.extend_from_slice(&styles[old.len() - after..]);
        self.text = text;
        self.set_character_styles(&kept);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextAlign;

    fn spans(spec: &TextSpec) -> Vec<(usize, usize)> {
        spec.runs.iter().map(|r| (r.start, r.end)).collect()
    }

    #[test]
    fn styles_stay_with_their_characters_while_typing() {
        let mut spec = TextSpec {
            text: "one two".into(),
            font: "A".into(),
            weight: 400,
            italic: false,
            size: 10.0,
            line_height: 1.0,
            spacing: 0.0,
            align: TextAlign::Left,
            underline: false,
            width: None,
            along: None,
            runs: Vec::new(),
            measured: (0.0, 0.0),
            options: Default::default(),
        };
        let bold = RunStyle {
            weight: Some(700),
            ..RunStyle::default()
        };
        spec.restyle(4, 7, &bold);
        assert_eq!(spans(&spec), [(4, 7)]);
        spec.retype("one and two".into());
        assert_eq!(spans(&spec), [(8, 11)]);
        spec.retype("one and twoé".into());
        assert_eq!(spans(&spec), [(8, 12)], "typed at the end, so bold too");
        spec.retype("twoé".into());
        assert_eq!(spans(&spec), [(0, 4)]);
        spec.unstyle(0, 2);
        assert_eq!(spans(&spec), [(2, 4)]);
        spec.override_runs(|s| s.weight = None);
        assert!(spec.runs.is_empty());
    }
}
