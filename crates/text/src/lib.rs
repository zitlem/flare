//! Turns text objects into glyph outlines, so text is drawn like any other shape.

#![cfg_attr(test, allow(clippy::unwrap_used))]

use cosmic_text::{
    Align, Attrs, Buffer, CacheKeyFlags, Command, Family, FontSystem, Metrics, Shaping, Style,
    SwashCache, Weight, fontdb,
};
use flare_model::kurbo::{BezPath, Point};
use flare_model::{TextAlign, TextSpec};
use flare_render::Outlines;
use std::collections::HashMap;

/// The outline of a laid out text and the space it takes.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    /// Glyphs, with the text box's top left at the origin.
    pub outline: BezPath,
    /// Width and height.
    pub size: (f64, f64),
}

/// Holds the loaded fonts. It reads no files by itself: fonts are handed to it.
pub struct TextEngine {
    fonts: FontSystem,
    swash: SwashCache,
    cache: HashMap<String, Layout>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    /// An engine without any font.
    pub fn new() -> Self {
        TextEngine {
            fonts: FontSystem::new_with_locale_and_db("en-US".into(), fontdb::Database::new()),
            swash: SwashCache::new(),
            cache: HashMap::new(),
        }
    }

    /// Adds a font file, which may hold several faces. Broken data is ignored.
    pub fn add_font(&mut self, data: Vec<u8>) {
        self.fonts.db_mut().load_font_data(data);
        self.cache.clear();
    }

    /// True if a font of this family has been added.
    pub fn has_family(&mut self, name: &str) -> bool {
        self.fonts
            .db_mut()
            .faces()
            .any(|f| f.families.iter().any(|(n, _)| n == name))
    }

    /// Lays out a text. Without any font the result is empty.
    pub fn layout(&mut self, spec: &TextSpec) -> Layout {
        if self.fonts.db_mut().is_empty() || spec.size <= 0.0 {
            return Layout::default();
        }
        let key = format!(
            "{}\u{1}{}\u{1}{} {} {} {} {} {:?} {:?}",
            spec.text,
            spec.font,
            spec.weight,
            spec.italic,
            spec.size,
            spec.line_height,
            spec.spacing,
            spec.align,
            spec.width,
        );
        if let Some(found) = self.cache.get(&key) {
            return found.clone();
        }
        let layout = self.build(spec);
        // Typing and resizing make many short-lived entries.
        if self.cache.len() > 500 {
            self.cache.clear();
        }
        self.cache.insert(key, layout.clone());
        layout
    }

    fn build(&mut self, spec: &TextSpec) -> Layout {
        let size = spec.size.min(2000.0) as f32;
        let line = (spec.size * spec.line_height).max(1.0) as f32;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, line));
        let attrs = Attrs::new()
            .family(Family::Name(&spec.font))
            .weight(Weight(spec.weight))
            .style(if spec.italic {
                Style::Italic
            } else {
                Style::Normal
            })
            .letter_spacing(spec.spacing as f32 / size)
            .cache_key_flags(CacheKeyFlags::DISABLE_HINTING);
        let align = match spec.align {
            TextAlign::Left => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::Right,
        };
        let mut width = spec.width.map(|w| w as f32);
        buffer.set_size(width, None);
        buffer.set_text(&spec.text, &attrs, Shaping::Advanced, Some(align));
        buffer.shape_until_scroll(&mut self.fonts, false);
        let widest = |b: &Buffer| b.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
        if width.is_none() {
            // Point text is as wide as its longest line; the others align within that.
            width = Some(widest(&buffer).ceil().max(1.0));
            buffer.set_size(width, None);
            buffer.shape_until_scroll(&mut self.fonts, false);
        }
        let mut outline = BezPath::new();
        let mut height = 0.0f32;
        let mut glyphs = Vec::new();
        for run in buffer.layout_runs() {
            height = height.max(run.line_top + run.line_height);
            for glyph in run.glyphs {
                let x = glyph.x + glyph.font_size * glyph.x_offset;
                let y = run.line_y + glyph.y - glyph.font_size * glyph.y_offset;
                glyphs.push((glyph.physical((0.0, 0.0), 1.0).cache_key, x, y));
            }
        }
        for (key, x, y) in glyphs {
            let Some(commands) = self.swash.get_outline_commands(&mut self.fonts, key) else {
                continue;
            };
            // Font coordinates grow upward.
            let at = |dx: f32, dy: f32| Point::new(f64::from(x + dx), f64::from(y - dy));
            for command in commands {
                match *command {
                    Command::MoveTo(p) => outline.move_to(at(p.x, p.y)),
                    Command::LineTo(p) => outline.line_to(at(p.x, p.y)),
                    Command::QuadTo(c, p) => outline.quad_to(at(c.x, c.y), at(p.x, p.y)),
                    Command::CurveTo(a, b, p) => {
                        outline.curve_to(at(a.x, a.y), at(b.x, b.y), at(p.x, p.y));
                    }
                    Command::Close => outline.close_path(),
                }
            }
        }
        Layout {
            outline,
            size: (f64::from(width.unwrap_or(0.0)), f64::from(height.max(line))),
        }
    }
}

impl Outlines for TextEngine {
    fn outline(&mut self, text: &TextSpec) -> BezPath {
        self.layout(text).outline
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_model::kurbo::Shape as _;

    fn spec(text: &str) -> TextSpec {
        TextSpec {
            text: text.into(),
            font: "Geneva".into(),
            weight: 400,
            italic: false,
            size: 40.0,
            line_height: 1.5,
            spacing: 0.0,
            align: TextAlign::Left,
            width: None,
            measured: (0.0, 0.0),
        }
    }

    #[test]
    fn no_font_draws_nothing() {
        assert!(
            TextEngine::new()
                .layout(&spec("a"))
                .outline
                .elements()
                .is_empty()
        );
    }

    /// Uses a font that ships with macOS; skipped elsewhere.
    #[test]
    fn lays_out_lines_inside_the_box() {
        let Ok(font) = std::fs::read("/System/Library/Fonts/Geneva.ttf") else {
            return;
        };
        let mut engine = TextEngine::new();
        engine.add_font(font);
        assert!(engine.has_family("Geneva"));
        let one = engine.layout(&spec("Hi"));
        let two = engine.layout(&spec("Hi\nHi there"));
        assert_eq!(one.size.1, 60.0);
        assert_eq!(two.size.1, 120.0);
        assert!(two.size.0 > one.size.0);
        let ink = one.outline.bounding_box();
        assert!(
            ink.x0 >= 0.0 && ink.y0 >= 0.0 && ink.y1 <= 60.0 && ink.x1 <= one.size.0 + 1.0,
            "{ink:?}"
        );
        let wrapped = engine.layout(&TextSpec {
            width: Some(110.0),
            ..spec("Hi there")
        });
        assert_eq!(wrapped.size, (110.0, 120.0));
    }
}
