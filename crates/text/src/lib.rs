//! Turns text objects into glyph outlines, so text is drawn like any other shape.

#![cfg_attr(test, allow(clippy::unwrap_used))]

use cosmic_text::{
    Align, Attrs, Buffer, CacheKey, CacheKeyFlags, Command, Family, FeatureTag, FontFeatures,
    FontSystem, LayoutGlyph, Metrics, Shaping, Style, SwashCache, Weight, fontdb,
};
use flare_model::kurbo::{
    Affine, BezPath, ParamCurve as _, ParamCurveArclen as _, PathSeg, Point, Rect, Shape as _,
};
use flare_model::{
    Color, Content, Document, Node, RunStyle, Smoothing, TextAlign, TextSpec, Vertical,
};
use flare_render::Outlines;
use std::collections::HashMap;

/// The outline of a laid out text and the space it takes.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    /// Glyphs, with the text box's top left at the origin.
    pub outline: BezPath,
    /// The same glyphs apart by the color their part of the text asks for.
    pub colors: Vec<(Option<Color>, BezPath)>,
    /// The same glyphs apart letter by letter, in reading order.
    pub letters: Vec<(Option<Color>, BezPath)>,
    /// Width and height.
    pub size: (f64, f64),
}

/// Families that cover the scripts in a text, for when its own font does not. Names that a
/// system does not have are simply not found.
pub fn fallback_families(text: &str) -> Vec<&'static str> {
    let mut families = Vec::new();
    for c in text.chars() {
        let covering: &[&str] = match u32::from(c) {
            0x0590..=0x05ff | 0xfb1d..=0xfb4f => &["Arial Hebrew", "Segoe UI"],
            0x0600..=0x06ff
            | 0x0750..=0x077f
            | 0x08a0..=0x08ff
            | 0xfb50..=0xfdff
            | 0xfe70..=0xfeff => &["Geeza Pro", "Segoe UI"],
            0x0900..=0x097f => &["Kohinoor Devanagari", "Nirmala UI"],
            0x0980..=0x09ff => &["Kohinoor Bangla", "Nirmala UI"],
            0x0a80..=0x0aff => &["Kohinoor Gujarati", "Nirmala UI"],
            0x0c00..=0x0c7f => &["Kohinoor Telugu", "Nirmala UI"],
            0x0e00..=0x0e7f => &["Thonburi", "Leelawadee UI"],
            0x1100..=0x11ff | 0xac00..=0xd7af => &["Apple SD Gothic Neo", "Malgun Gothic"],
            0x3040..=0x30ff => &["Hiragino Sans", "Yu Gothic"],
            0x2e80..=0x303f | 0x3400..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef => {
                &["Hiragino Sans GB", "Microsoft YaHei"]
            }
            // Anything else beyond Latin, Greek, Cyrillic and common signs.
            0x0530..=0x058f | 0x0700..=0x074f | 0x0780..=0x08ff | 0x0a00..=0x1cff => {
                &["Arial Unicode MS"]
            }
            _ => &[],
        };
        for family in covering {
            if !families.contains(family) {
                families.push(*family);
            }
        }
    }
    families
}

/// The families the texts of a drawing name.
pub fn families_named(document: &Document) -> Vec<String> {
    fn visit(node: &Node, names: &mut Vec<String>) {
        if let Content::Text { text, .. } = &node.content {
            names.push(text.font.clone());
            names.extend(text.runs.iter().filter_map(|r| r.style.font.clone()));
        }
        node.children().iter().for_each(|c| visit(c, names));
    }
    let mut names = Vec::new();
    document.all_layers().for_each(|l| visit(l, &mut names));
    names.sort();
    names.dedup();
    names
}

/// Every family a drawing needs: those its texts name, and fallbacks for their scripts.
pub fn families_needed(document: &Document) -> Vec<String> {
    fn visit(node: &Node, names: &mut Vec<String>) {
        if let Content::Text { text, .. } = &node.content {
            names.push(text.font.clone());
            names.extend(text.runs.iter().filter_map(|r| r.style.font.clone()));
            names.extend(fallback_families(&text.text).into_iter().map(String::from));
        }
        node.children().iter().for_each(|c| visit(c, names));
    }
    let mut names = Vec::new();
    document.all_layers().for_each(|l| visit(l, &mut names));
    names.sort();
    names.dedup();
    names
}

/// A layout from its letters, each with the number of its color.
fn assembled(colors: Vec<Option<Color>>, letters: Letters, size: (f64, f64)) -> Layout {
    let mut inks = vec![BezPath::new(); colors.len()];
    let mut apart = Vec::new();
    for (_, color, letter) in letters {
        if let Some(ink) = inks.get_mut(color) {
            ink.extend(letter.elements().iter().copied());
            if !letter.elements().is_empty() {
                apart.push((colors[color], letter));
            }
        }
    }
    Layout {
        outline: joined(&inks),
        colors: colors.into_iter().zip(inks).collect(),
        letters: apart,
        size,
    }
}

/// Glyphs gathered into letters: where each came from in the text, its color and its outline.
type Letters = Vec<((usize, usize), usize, BezPath)>;

/// The letter for a place in the text. A letter drawn with several glyphs, such as one with a
/// separate accent, stays in one piece.
fn letter(letters: &mut Letters, from: (usize, usize), color: usize) -> &mut BezPath {
    if letters.last().is_none_or(|l| (l.0, l.1) != (from, color)) {
        letters.push((from, color, BezPath::new()));
    }
    let last = letters.len() - 1;
    &mut letters[last].2
}

/// All the glyphs together.
fn joined(inks: &[BezPath]) -> BezPath {
    inks.iter()
        .flat_map(|p| p.elements().iter().copied())
        .collect::<Vec<_>>()
        .into_iter()
        .fold(BezPath::new(), |mut all, e| {
            all.push(e);
            all
        })
}

/// How far to move each glyph of a line so that it fills `width`: the room left over goes to
/// the spaces, or between the letters of a line without any.
fn stretched(text: &str, glyphs: &[LayoutGlyph], width: f32) -> Vec<f32> {
    let space = |g: &LayoutGlyph| {
        text.get(g.start..g.end)
            .is_some_and(|c| c.chars().all(char::is_whitespace))
    };
    let mut shifts = vec![0.0; glyphs.len()];
    let inked = |g: &&LayoutGlyph| !space(g);
    let (Some(first), Some(last)) = (
        glyphs.iter().position(|g| !space(g)),
        glyphs.iter().rposition(|g| !space(g)),
    ) else {
        return shifts;
    };
    let end = glyphs
        .iter()
        .filter(inked)
        .map(|g| g.x + g.w)
        .fold(0.0, f32::max);
    let spare = width - end;
    if spare <= 0.0 || first == last {
        return shifts;
    }
    let spaces = glyphs[first..=last].iter().filter(|g| space(g)).count();
    let steps = if spaces > 0 { spaces } else { last - first };
    let each = spare / steps as f32;
    let mut passed = 0;
    for (i, glyph) in glyphs.iter().enumerate().skip(first) {
        shifts[i] = each * passed.min(steps) as f32;
        if spaces == 0 || space(glyph) {
            passed += 1;
        }
    }
    shifts
}

/// Adds a bar to some letters, wound the same way so that where they cross stays filled.
fn underline(ink: &mut BezPath, area: Rect) {
    let mut bar = area.to_path(0.1);
    if ink.area() * bar.area() < 0.0 {
        bar = bar.reverse_subpaths();
    }
    ink.extend(bar.elements().iter().copied());
}

/// How one part of a text is set; `line` is the line height at the text's own size.
fn attributes<'a>(spec: &'a TextSpec, style: &'a RunStyle, line: f32, color: usize) -> Attrs<'a> {
    let size = spec.size.min(2000.0) as f32;
    let own = style.size.unwrap_or(spec.size).clamp(1.0, 2000.0) as f32;
    let slanted = style.italic.unwrap_or(spec.italic);
    let font = style.font.as_deref().unwrap_or(&spec.font);
    let attrs = Attrs::new()
        .family(Family::Name(font))
        .weight(Weight(style.weight.unwrap_or(spec.weight)))
        .style(if slanted {
            Style::Italic
        } else {
            Style::Normal
        })
        .letter_spacing(
            (spec.spacing + style.kern.unwrap_or(0.0)).clamp(-1000.0, 1000.0) as f32 / own,
        )
        .cache_key_flags(CacheKeyFlags::DISABLE_HINTING)
        // The color's number, and in the lowest bit whether it is underlined.
        .metadata(color * 2 + usize::from(style.underline.unwrap_or(spec.underline)));
    let attrs = if spec.options.no_kerning {
        let mut features = FontFeatures::new();
        features.disable(FeatureTag::KERNING);
        attrs.font_features(features)
    } else {
        attrs
    };
    // Crisp letters are fitted to whole pixels.
    let attrs = if spec.options.smoothing == Smoothing::Crisp {
        attrs.cache_key_flags(CacheKeyFlags::empty())
    } else {
        attrs
    };
    match style.size {
        // Lines grow with the largest letters on them.
        Some(_) => attrs.metrics(Metrics::new(own, line * own / size)),
        None => attrs,
    }
}

/// Gives the buffer the text with each part's style, and returns the colors in use; a glyph's
/// metadata says which of them is its own.
fn fill(
    buffer: &mut Buffer,
    spec: &TextSpec,
    line: f32,
    align: Option<Align>,
) -> Vec<Option<Color>> {
    let whole = RunStyle::default();
    let plain = attributes(spec, &whole, line, 0);
    let mut colors = vec![None];
    if spec.runs.is_empty() {
        buffer.set_text(&spec.text, &plain, Shaping::Advanced, align);
        return colors;
    }
    let styles = spec.character_styles();
    let mut pieces: Vec<(usize, RunStyle)> = Vec::new();
    for (i, (at, _)) in spec.text.char_indices().enumerate() {
        let style = styles.get(i).cloned().unwrap_or_default();
        if pieces.last().is_none_or(|(_, last)| *last != style) {
            pieces.push((at, style));
        }
    }
    let ends: Vec<usize> = pieces
        .iter()
        .skip(1)
        .map(|p| p.0)
        .chain([spec.text.len()])
        .collect();
    let spans: Vec<(&str, Attrs)> = pieces
        .iter()
        .zip(ends)
        .map(|((start, style), end)| {
            let color = colors
                .iter()
                .position(|c| *c == style.color)
                .unwrap_or_else(|| {
                    colors.push(style.color);
                    colors.len() - 1
                });
            (
                &spec.text[*start..end],
                attributes(spec, style, line, color),
            )
        })
        .collect();
    buffer.set_rich_text(spans, &plain, Shaping::Advanced, align);
    colors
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
            "{:?}{}{:?}{:?}\u{1}{}\u{1}{}\u{1}{} {} {} {} {} {:?} {:?}",
            spec.options,
            spec.underline,
            spec.runs,
            spec.along,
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
        let layout = match &spec.along {
            Some(path) => self.build_along(spec, &path.to_bez()),
            None if spec.options.vertical != Vertical::Off => self.build_vertical(spec),
            None => self.build(spec),
        };
        // Typing and resizing make many short-lived entries.
        if self.cache.len() > 500 {
            self.cache.clear();
        }
        self.cache.insert(key, layout.clone());
        layout
    }

    /// Lays the first line out along a path: each letter stands on it, turned to follow.
    fn build_along(&mut self, spec: &TextSpec, path: &BezPath) -> Layout {
        let line = spec.text.lines().next().unwrap_or("").to_string();
        let flat = TextSpec {
            text: line,
            width: None,
            along: None,
            align: TextAlign::Left,
            ..spec.clone()
        };
        let segments: Vec<(PathSeg, f64)> = path.segments().map(|s| (s, s.arclen(0.1))).collect();
        let length: f64 = segments.iter().map(|s| s.1).sum();
        if length <= 0.0 {
            return Layout::default();
        }
        let size = flat.size.min(2000.0) as f32;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.2));
        let colors = fill(&mut buffer, &flat, size * 1.2, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut glyphs = Vec::new();
        let mut width = 0.0f32;
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            for glyph in run.glyphs {
                let y = glyph.y - glyph.font_size * glyph.y_offset;
                glyphs.push((
                    glyph.physical((0.0, 0.0), 1.0).cache_key,
                    glyph.x,
                    y,
                    glyph.w,
                    glyph.metadata / 2,
                    (run.line_i, glyph.start),
                ));
            }
        }
        // Alignment moves the text along the path.
        let start = match spec.align {
            TextAlign::Left | TextAlign::Justify => 0.0,
            TextAlign::Center => (length - f64::from(width)) / 2.0,
            TextAlign::Right => length - f64::from(width),
        };
        let mut letters = Letters::new();
        for (key, x, y, advance, color, from) in glyphs {
            let half = f64::from(advance) / 2.0;
            let middle = start + f64::from(x) + half;
            if middle < 0.0 || middle > length {
                continue;
            }
            // The point and direction that far along.
            let mut left = middle;
            let found = segments.iter().find(|(_, l)| {
                let here = left <= *l;
                if !here {
                    left -= l;
                }
                here
            });
            let Some((segment, _)) = found.or(segments.last()) else {
                continue;
            };
            let t = segment.inv_arclen(left.max(0.0), 0.1);
            let at = segment.eval(t);
            let ahead = segment.eval((t + 0.001).min(1.0)) - segment.eval((t - 0.001).max(0.0));
            let place = Affine::translate(at.to_vec2())
                * Affine::rotate(ahead.atan2())
                * Affine::translate((-half, f64::from(y)));
            let mut shape = BezPath::new();
            self.glyph(key, 0.0, 0.0, &mut shape);
            letter(&mut letters, from, color).extend((place * shape).elements().iter().copied());
        }
        assembled(colors, letters, (f64::from(width), f64::from(size * 1.2)))
    }

    /// Upright letters set one under another in columns. A box's width limits the height of
    /// the columns.
    fn build_vertical(&mut self, spec: &TextSpec) -> Layout {
        let size = spec.size.min(2000.0);
        let column = spec.leading();
        let limit = spec.width.filter(|w| w.is_finite()).unwrap_or(f64::MAX);
        let styles = spec.character_styles();
        let mut colors: Vec<Option<Color>> = vec![None];
        // Each letter: its column, its top, its height, and its character number.
        let mut placed: Vec<(usize, f64, char, RunStyle)> = Vec::new();
        let (mut at_column, mut y, mut tallest) = (0usize, 0.0f64, 0.0f64);
        for (i, c) in spec.text.chars().take(20_000).enumerate() {
            if c == '\n' {
                (at_column, y) = (at_column + 1, 0.0);
                continue;
            }
            let style = styles.get(i).cloned().unwrap_or_default();
            let own = style.size.unwrap_or(spec.size).clamp(1.0, 2000.0);
            let step = (own + spec.spacing + style.kern.unwrap_or(0.0)).max(1.0);
            if y > 0.0 && y + own > limit {
                (at_column, y) = (at_column + 1, 0.0);
            }
            placed.push((at_column, y, c, style));
            y += step;
            tallest = tallest.max(y);
        }
        let columns = at_column + 1;
        let width = column * columns as f64;
        let mut letters = Letters::new();
        for (number, (at_column, y, c, style)) in placed.into_iter().enumerate() {
            if c.is_whitespace() {
                continue;
            }
            let own = style.size.unwrap_or(spec.size).clamp(1.0, 2000.0) as f32;
            let color = colors
                .iter()
                .position(|k| *k == style.color)
                .unwrap_or_else(|| {
                    colors.push(style.color);
                    colors.len() - 1
                });
            let one = TextSpec {
                text: c.to_string(),
                runs: Vec::new(),
                width: None,
                size: size.max(1.0),
                ..spec.clone()
            };
            let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(own, own * 1.2));
            let plain = RunStyle {
                kern: None,
                color: None,
                size: Some(f64::from(own)),
                ..style
            };
            let attrs = attributes(&one, &plain, own * 1.2, 0);
            buffer.set_text(&one.text, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut self.fonts, false);
            let glyphs: Vec<_> = buffer
                .layout_runs()
                .flat_map(|r| {
                    r.glyphs
                        .iter()
                        .map(|g| (g.physical((0.0, 0.0), 1.0).cache_key, g.x, g.w))
                })
                .collect();
            let advance: f32 = glyphs.iter().map(|g| g.2).sum();
            let place = match spec.options.vertical {
                Vertical::RightToLeft => columns - 1 - at_column,
                _ => at_column,
            };
            let left = column * place as f64 + (column - f64::from(advance)) / 2.0;
            for (key, x, _) in glyphs {
                let ink = letter(&mut letters, (0, number), color);
                self.glyph(key, left as f32 + x, y as f32 + own * 0.88, ink);
            }
        }
        assembled(colors, letters, (width, tallest.max(size * 1.2)))
    }

    /// Adds one glyph with its origin at (x, y).
    fn glyph(&mut self, key: CacheKey, x: f32, y: f32, outline: &mut BezPath) {
        let Some(commands) = self.swash.get_outline_commands(&mut self.fonts, key) else {
            return;
        };
        // Font coordinates grow upward.
        let at = |dx: f32, dy: f32| Point::new(f64::from(x + dx), f64::from(y - dy));
        for command in commands {
            match *command {
                Command::MoveTo(p) => outline.move_to(at(p.x, p.y)),
                Command::LineTo(p) => outline.line_to(at(p.x, p.y)),
                Command::QuadTo(c, p) => outline.quad_to(at(c.x, c.y), at(p.x, p.y)),
                Command::CurveTo(a, b, p) => {
                    outline.curve_to(at(a.x, a.y), at(b.x, b.y), at(p.x, p.y))
                }
                Command::Close => outline.close_path(),
            }
        }
    }

    fn build(&mut self, spec: &TextSpec) -> Layout {
        let size = spec.size.min(2000.0) as f32;
        let line = spec.leading() as f32;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, line));
        let align = match spec.align {
            // Stretched here, once the lines are known.
            TextAlign::Left | TextAlign::Justify => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::Right,
        };
        let mut width = spec.width.map(|w| w as f32);
        buffer.set_size(width, None);
        let colors = fill(&mut buffer, spec, line, Some(align));
        buffer.shape_until_scroll(&mut self.fonts, false);
        let widest = |b: &Buffer| b.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
        if width.is_none() {
            // Point text is as wide as its longest line; the others align within that.
            width = Some(widest(&buffer).ceil().max(1.0));
            buffer.set_size(width, None);
            buffer.shape_until_scroll(&mut self.fonts, false);
        }
        let mut height = 0.0f32;
        let mut glyphs = Vec::new();
        // Left, right, top and thickness of each underline, with its color.
        let mut lines = Vec::new();
        let runs: Vec<_> = buffer.layout_runs().collect();
        for (at, run) in runs.iter().enumerate() {
            height = height.max(run.line_top + run.line_height);
            let paragraph = |i: usize| runs.get(i).is_some_and(|r| r.line_i == run.line_i);
            // The last line of a wrapped paragraph is left as it falls.
            let closing = at > 0 && paragraph(at - 1) && !paragraph(at + 1);
            let shifts = match width {
                Some(width) if spec.align == TextAlign::Justify && !run.rtl && !closing => {
                    stretched(run.text, run.glyphs, width)
                }
                _ => vec![0.0; run.glyphs.len()],
            };
            let mut under: Option<(f32, f32, f32, usize)> = None;
            for (glyph, shift) in run.glyphs.iter().zip(shifts) {
                let x = glyph.x + glyph.font_size * glyph.x_offset + shift;
                let y = run.line_y + glyph.y - glyph.font_size * glyph.y_offset;
                let key = glyph.physical((0.0, 0.0), 1.0).cache_key;
                let color = glyph.metadata / 2;
                glyphs.push((key, x, y, color, (run.line_i, glyph.start)));
                if glyph.metadata % 2 == 0 {
                    lines.extend(under.take().map(|u| (u, run.line_y)));
                    continue;
                }
                let (left, right) = (glyph.x + shift, glyph.x + shift + glyph.w);
                match &mut under {
                    Some(line) if line.3 == color => {
                        line.0 = line.0.min(left);
                        line.1 = line.1.max(right);
                        line.2 = line.2.max(glyph.font_size);
                    }
                    _ => {
                        lines.extend(under.take().map(|u| (u, run.line_y)));
                        under = Some((left, right, glyph.font_size, color));
                    }
                }
            }
            lines.extend(under.map(|u| (u, run.line_y)));
        }
        let mut letters = Letters::new();
        for (key, x, y, color, from) in glyphs {
            self.glyph(key, x, y, letter(&mut letters, from, color));
        }
        for (number, ((left, right, size, color), baseline)) in lines.into_iter().enumerate() {
            {
                let top = f64::from(baseline + size * 0.1);
                let area = Rect::new(
                    f64::from(left),
                    top,
                    f64::from(right),
                    top + f64::from(size * 0.065).max(1.0),
                );
                // An underline is a piece of its own.
                underline(letter(&mut letters, (usize::MAX, number), color), area);
            }
        }
        let size = (f64::from(width.unwrap_or(0.0)), f64::from(height.max(line)));
        assembled(colors, letters, size)
    }
}

impl Outlines for TextEngine {
    fn outline(&mut self, text: &TextSpec) -> BezPath {
        self.layout(text).outline
    }

    fn colored(&mut self, text: &TextSpec) -> Vec<(Option<Color>, BezPath)> {
        self.layout(text).colors
    }

    fn letters(&mut self, text: &TextSpec) -> Vec<(Option<Color>, BezPath)> {
        self.layout(text).letters
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font of this Mac or whatever system runs the tests, if there is one.
    fn with_font() -> Option<TextEngine> {
        let data = std::fs::read("/System/Library/Fonts/Geneva.ttf").ok()?;
        let mut engine = TextEngine::new();
        engine.add_font(data);
        Some(engine)
    }

    #[test]
    fn leading_columns_and_kerning_change_the_layout() {
        let Some(mut engine) = with_font() else {
            return;
        };
        let plain = engine.layout(&spec("AV\nTo"));
        let mut led = spec("AV\nTo");
        led.options.leading = Some(100.0);
        assert!(engine.layout(&led).size.1 > plain.size.1 + 50.0);
        let mut wide = spec("AV\nTo");
        wide.restyle(
            0,
            1,
            &RunStyle {
                kern: Some(30.0),
                ..RunStyle::default()
            },
        );
        assert!(engine.layout(&wide).size.0 > plain.size.0 + 20.0);
        let mut down = spec("AB\nC");
        down.options.vertical = Vertical::RightToLeft;
        let columns = engine.layout(&down);
        assert_eq!(columns.size.0, 2.0 * down.leading());
        assert!(columns.size.1 >= 80.0);
        let first_column = columns.outline.bounding_box();
        assert!(first_column.x1 > down.leading() && first_column.x0 < down.leading());
        let mut loose = spec("To");
        loose.options.no_kerning = true;
        assert!(engine.layout(&loose).size.0 >= engine.layout(&spec("To")).size.0);
    }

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
            underline: false,
            width: None,
            along: None,
            runs: Vec::new(),
            measured: (0.0, 0.0),
            options: Default::default(),
        }
    }

    #[test]
    fn parts_of_a_text_take_their_own_size_and_color() {
        let Ok(font) = std::fs::read("/System/Library/Fonts/Geneva.ttf") else {
            return;
        };
        let mut engine = TextEngine::new();
        engine.add_font(font);
        let mut mixed = spec("ab cd");
        let plain = engine.layout(&mixed);
        mixed.restyle(
            3,
            5,
            &RunStyle {
                size: Some(80.0),
                color: Some(Color([255, 0, 0, 255])),
                ..RunStyle::default()
            },
        );
        let layout = engine.layout(&mixed);
        assert!(layout.size.0 > plain.size.0 && layout.size.1 > plain.size.1);
        assert_eq!(layout.colors.len(), 2);
        let (first, second) = (
            layout.colors[0].1.bounding_box(),
            layout.colors[1].1.bounding_box(),
        );
        assert!(second.x0 > first.x1 && second.height() > first.height() * 1.5);
    }

    #[test]
    fn each_letter_comes_apart_whole() {
        let Some(mut engine) = with_font() else {
            return;
        };
        // Holes and dots stay with their letter, and spaces give no piece.
        for text in ["Bio é", "e\u{301}o a"] {
            let layout = engine.layout(&spec(text));
            let expected = if text.starts_with('B') { 4 } else { 3 };
            assert_eq!(layout.letters.len(), expected, "{text}");
            let elements: usize = layout.letters.iter().map(|l| l.1.elements().len()).sum();
            assert_eq!(elements, layout.outline.elements().len());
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
        // Along a path running straight down, the letters turn to follow it.
        let down = flare_model::Path::single(
            vec![
                flare_model::Anchor::corner(Point::new(50.0, 0.0)),
                flare_model::Anchor::corner(Point::new(50.0, 200.0)),
            ],
            false,
        );
        let turned = engine.layout(&TextSpec {
            along: Some(down),
            ..spec("Hi there")
        });
        let ink = turned.outline.bounding_box();
        assert!(
            ink.height() > ink.width() * 2.0 && ink.x0 >= 49.0,
            "{ink:?}"
        );
    }

    /// An engine holding the given system fonts, or `None` away from macOS.
    fn engine(files: &[&str]) -> Option<TextEngine> {
        let mut engine = TextEngine::new();
        for file in files {
            engine.add_font(std::fs::read(format!("/System/Library/Fonts/{file}")).ok()?);
        }
        Some(engine)
    }

    fn width(engine: &mut TextEngine, font: &str, text: &str) -> f64 {
        engine
            .layout(&TextSpec {
                font: font.into(),
                ..spec(text)
            })
            .size
            .0
    }

    /// Where the ink of the first character lies, and that of the rest.
    fn first_and_rest(engine: &mut TextEngine, font: &str, text: &str) -> (f64, f64) {
        let mut marked = TextSpec {
            font: font.into(),
            ..spec(text)
        };
        marked.restyle(
            0,
            1,
            &RunStyle {
                color: Some(Color([255, 0, 0, 255])),
                ..RunStyle::default()
            },
        );
        let colors = engine.layout(&marked).colors;
        let center = |first: bool| {
            let ink = colors.iter().find(|(c, _)| c.is_some() == first).unwrap();
            ink.1.bounding_box().center().x
        };
        (center(true), center(false))
    }

    #[test]
    fn right_to_left_text_starts_at_the_right() {
        let Some(mut engine) = engine(&["ArialHB.ttc", "Geneva.ttf"]) else {
            return;
        };
        let (first, rest) = first_and_rest(&mut engine, "Arial Hebrew", "\u{5d0}\u{5d1}");
        assert!(first > rest, "Hebrew runs right to left: {first} {rest}");
        let (first, rest) = first_and_rest(&mut engine, "Geneva", "ab");
        assert!(first < rest);
    }

    #[test]
    fn arabic_letters_join_and_thai_marks_stack() {
        let Some(mut engine) = engine(&["GeezaPro.ttc", "ThonburiUI.ttc"]) else {
            return;
        };
        let beh = "\u{628}";
        let alone = width(&mut engine, "Geeza Pro", beh);
        let joined = width(&mut engine, "Geeza Pro", &beh.repeat(3));
        assert!(alone > 0.0 && joined < alone * 2.5, "{alone} {joined}");
        // A consonant with a vowel and a tone mark above it is no wider than the consonant.
        let bare = width(&mut engine, ".Thonburi UI", "\u{e17}");
        let marked = width(&mut engine, ".Thonburi UI", "\u{e17}\u{e35}\u{e48}");
        assert!((bare - marked).abs() <= 1.0, "{bare} {marked}");
    }

    #[test]
    fn devanagari_forms_conjuncts() {
        let Some(mut engine) = engine(&["Kohinoor.ttc"]) else {
            return;
        };
        let font = "Kohinoor Devanagari";
        let apart = width(&mut engine, font, "\u{915}") + width(&mut engine, font, "\u{937}");
        let together = width(&mut engine, font, "\u{915}\u{94d}\u{937}");
        assert!(together > 0.0 && together < apart, "{together} {apart}");
    }

    #[test]
    fn a_script_the_font_lacks_comes_from_a_fallback() {
        let Some(mut engine) = engine(&["Geneva.ttf", "GeezaPro.ttc"]) else {
            return;
        };
        let arabic = "\u{645}\u{631}\u{62d}\u{628}\u{627}";
        assert_eq!(fallback_families(arabic), ["Geeza Pro", "Segoe UI"]);
        assert!(fallback_families("Hello, Ω €").is_empty());
        let layout = engine.layout(&spec(arabic));
        assert!(!layout.outline.elements().is_empty());
    }

    #[test]
    fn justified_lines_fill_the_box_and_underlines_sit_below() {
        let Some(mut engine) = engine(&["Geneva.ttf"]) else {
            return;
        };
        let boxed = |align, underline| TextSpec {
            width: Some(400.0),
            align,
            underline,
            ..spec("aa bb cc")
        };
        let plain = engine.layout(&boxed(TextAlign::Left, false)).outline;
        let spread = engine.layout(&boxed(TextAlign::Justify, false)).outline;
        let (plain, spread) = (plain.bounding_box(), spread.bounding_box());
        assert!(plain.x1 < 200.0 && spread.x1 > 390.0 && spread.x1 <= 400.0);
        assert!((plain.x0 - spread.x0).abs() < 1e-6);
        let under = engine.layout(&boxed(TextAlign::Justify, true)).outline;
        let under = under.bounding_box();
        assert!(under.y1 > spread.y1 + 2.0 && under.x1 >= spread.x1);
        // The last line of a wrapped paragraph is not stretched.
        let wrapped = engine.layout(&TextSpec {
            width: Some(130.0),
            align: TextAlign::Justify,
            ..spec("aaa bbb c")
        });
        assert_eq!(wrapped.size.1, 120.0);
    }
}
