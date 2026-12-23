//! Photoshop files. Reading keeps layers, groups, masks, blend modes and the words of text
//! layers; writing gives each object its own layer. Every length in the file is checked, so a
//! damaged file is refused and never panics.

use crate::{Error, MAX_SIDE, Pixels};
use flare_model::kurbo::Affine;
use flare_model::{
    Blend, Color, Content, Document, Mask, Node, Paint, Raster, Style, TextAlign, TextSpec,
};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Most pixels all layers of a file may hold together.
const MOST_PIXELS: u64 = 1 << 27;
const MOST_LAYERS: usize = 2000;

/// Reads big-endian values, giving `None` past the end.
#[derive(Clone, Copy)]
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_be_bytes)
    }
    fn i16(&mut self) -> Option<i16> {
        self.array().map(i16::from_be_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_be_bytes)
    }
    fn i32(&mut self) -> Option<i32> {
        self.array().map(i32::from_be_bytes)
    }
    fn f64(&mut self) -> Option<f64> {
        self.array().map(f64::from_be_bytes)
    }
    /// A part that starts with its own length.
    fn section(&mut self) -> Option<Reader<'a>> {
        let n = self.u32()? as usize;
        self.take(n).map(Reader)
    }
}

/// Undoes PackBits into exactly `length` bytes.
fn unpack(mut from: &[u8], length: usize, out: &mut Vec<u8>) {
    let end = out.len() + length;
    while out.len() < end {
        let Some((&n, rest)) = from.split_first() else {
            break;
        };
        from = rest;
        let n = n as i8;
        if n >= 0 {
            let count = (n as usize + 1).min(from.len()).min(end - out.len());
            out.extend_from_slice(&from[..count]);
            from = &from[count..];
        } else if n != -128 {
            let Some((&value, rest)) = from.split_first() else {
                break;
            };
            from = rest;
            let count = ((1 - i32::from(n)) as usize).min(end - out.len());
            out.resize(out.len() + count, value);
        }
    }
    out.resize(end, 0);
}

/// One channel of `width` by `height`, eight bits a sample.
fn channel(data: &mut Reader, width: usize, height: usize, depth: u16) -> Option<Vec<u8>> {
    let sample = usize::from(depth / 8);
    let row = width.checked_mul(sample)?;
    let size = row.checked_mul(height)?;
    let compression = data.u16()?;
    let bytes = match compression {
        0 => data.take(size)?.to_vec(),
        1 => {
            let mut counts = Vec::with_capacity(height);
            for _ in 0..height {
                counts.push(usize::from(data.u16()?));
            }
            let mut out = Vec::with_capacity(size);
            for count in counts {
                unpack(data.take(count)?, row, &mut out);
            }
            out
        }
        _ => return None,
    };
    // The high byte of each sample.
    Some(bytes.chunks_exact(sample).map(|s| s[0]).collect())
}

struct Layer<'a> {
    top: i32,
    left: i32,
    width: usize,
    height: usize,
    channels: Vec<(i16, usize)>,
    blend: [u8; 4],
    opacity: u8,
    hidden: bool,
    clipped: bool,
    name: String,
    /// 1 or 2 opens a group (read last), 3 closes it.
    section: u32,
    /// Top, left, width, height and the value outside, of the user mask.
    mask: Option<(i32, i32, usize, usize, u8)>,
    text: Option<&'a [u8]>,
}

fn utf16(bytes: &[u8]) -> String {
    char::decode_utf16(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_be_bytes(*p)),
    )
    .map(|c| c.unwrap_or('\u{fffd}'))
    .filter(|&c| c != '\0')
    .collect()
}

fn size_of(from: i32, to: i32) -> Option<usize> {
    let n = i64::from(to) - i64::from(from);
    (0..=i64::from(MAX_SIDE)).contains(&n).then_some(n as usize)
}

fn record<'a>(r: &mut Reader<'a>) -> Option<Layer<'a>> {
    let (top, left, bottom, right) = (r.i32()?, r.i32()?, r.i32()?, r.i32()?);
    let count = usize::from(r.u16()?);
    if count > 60 {
        return None;
    }
    let mut channels = Vec::with_capacity(count);
    for _ in 0..count {
        channels.push((r.i16()?, r.u32()? as usize));
    }
    r.take(4)?;
    let blend = r.array()?;
    let opacity = r.u8()?;
    let clipped = r.u8()? != 0;
    let flags = r.u8()?;
    r.u8()?;
    let mut extra = r.section()?;
    let mut mask_data = extra.section()?;
    let mask = (mask_data.0.len() >= 18)
        .then(|| {
            let (t, l, b, rt) = (
                mask_data.i32()?,
                mask_data.i32()?,
                mask_data.i32()?,
                mask_data.i32()?,
            );
            let outside = mask_data.u8()?;
            Some((t, l, size_of(l, rt)?, size_of(t, b)?, outside))
        })
        .flatten();
    extra.section()?;
    let length = usize::from(extra.u8()?);
    let mut name = String::from_utf8_lossy(extra.take(length)?).into_owned();
    // The name is padded to a multiple of four, its length byte included.
    extra.take((4 - (length + 1) % 4) % 4)?;
    let (mut section, mut text) = (0, None);
    while extra.0.len() >= 12 {
        extra.take(4)?;
        let key: [u8; 4] = extra.array()?;
        let length = extra.u32()? as usize;
        let data = extra.take(length)?;
        // Blocks are padded to even lengths.
        if length % 2 == 1 {
            extra.take(1);
        }
        match &key {
            b"luni" => {
                let mut d = Reader(data);
                let units = d.u32()? as usize;
                name = utf16(d.take(units.checked_mul(2)?)?);
            }
            b"lsct" | b"lsdk" => section = Reader(data).u32()?,
            b"TySh" => text = Some(data),
            _ => {}
        }
    }
    Some(Layer {
        top,
        left,
        width: size_of(left, right)?,
        height: size_of(top, bottom)?,
        channels,
        blend,
        opacity,
        hidden: flags & 2 != 0,
        clipped,
        name,
        section,
        mask,
        text,
    })
}

const BLENDS: [(&[u8; 4], Blend); 18] = [
    (b"norm", Blend::Normal),
    (b"mul ", Blend::Multiply),
    (b"scrn", Blend::Screen),
    (b"over", Blend::Overlay),
    (b"dark", Blend::Darken),
    (b"lite", Blend::Lighten),
    (b"div ", Blend::ColorDodge),
    (b"idiv", Blend::ColorBurn),
    (b"hLit", Blend::HardLight),
    (b"sLit", Blend::SoftLight),
    (b"diff", Blend::Difference),
    (b"smud", Blend::Exclusion),
    (b"hue ", Blend::Hue),
    (b"sat ", Blend::Saturation),
    (b"colr", Blend::Color),
    (b"lum ", Blend::Luminosity),
    (b"lddg", Blend::Additive),
    (b"lbrn", Blend::Subtractive),
];

/// Red, green and blue from a layer's or the composite's color channels.
fn rgb(mode: u16, planes: &[Option<Vec<u8>>; 4], i: usize) -> [u8; 3] {
    let at = |k: usize, or: u8| {
        planes[k]
            .as_ref()
            .and_then(|p| p.get(i))
            .copied()
            .unwrap_or(or)
    };
    match mode {
        1 => [at(0, 0); 3],
        4 => {
            // Stored inverted: 255 is no ink.
            let k = u32::from(at(3, 255));
            [0, 1, 2].map(|c| ((u32::from(at(c, 255)) * k) / 255) as u8)
        }
        _ => [at(0, 0), at(1, 0), at(2, 0)],
    }
}

/// The number after `key` in a text layer's engine data.
fn after<'a>(data: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    data.windows(key.len())
        .position(|w| w == key)
        .map(|i| &data[i + key.len()..])
}

fn leading_numbers(data: &[u8], count: usize) -> Vec<f64> {
    String::from_utf8_lossy(&data[..data.len().min(200)])
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter_map(|w| w.parse().ok())
        .take(count)
        .collect()
}

/// The words of a text layer with their place, size and color.
fn text_of(data: &[u8]) -> Option<(TextSpec, Color, Affine)> {
    let mut r = Reader(data);
    r.u16()?;
    let mut m = [0.0; 6];
    for v in &mut m {
        *v = r.f64()?;
    }
    if !m.iter().all(|v| v.is_finite() && v.abs() < 1e7) {
        return None;
    }
    let mut words = Reader(after(data, b"Txt TEXT")?);
    let units = words.u32()? as usize;
    if units > 100_000 {
        return None;
    }
    let text = utf16(words.take(units * 2)?).replace('\r', "\n");
    if text.trim().is_empty() {
        return None;
    }
    let engine = after(data, b"EngineData").unwrap_or(data);
    let size = after(engine, b"/FontSize ")
        .and_then(|d| leading_numbers(d, 1).first().copied())
        .filter(|s| *s > 0.0)
        .unwrap_or(24.0)
        .min(2000.0);
    let color = after(engine, b"/FillColor")
        .and_then(|d| after(d, b"/Values ["))
        .map(|d| leading_numbers(d, 4))
        .filter(|v| v.len() == 4)
        .map_or(Color::BLACK, |v| {
            let byte = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
            Color([byte(v[1]), byte(v[2]), byte(v[3]), byte(v[0])])
        });
    let font = after(engine, b"/FontSet")
        .and_then(|d| after(d, b"/Name (\xfe\xff"))
        .map(|d| utf16(&d[..d.iter().position(|&b| b == b')').unwrap_or(0) & !1]))
        .filter(|f| !f.is_empty())
        .map_or_else(
            || "Helvetica Neue".into(),
            |f| f.split('-').next().unwrap_or(&f).to_string(),
        );
    let justification = after(engine, b"/Justification ")
        .and_then(|d| leading_numbers(d, 1).first().copied())
        .unwrap_or(0.0);
    let spec = TextSpec {
        text,
        font,
        weight: 400,
        italic: false,
        size,
        line_height: 1.2,
        spacing: 0.0,
        align: match justification as u32 {
            1 => TextAlign::Right,
            2 => TextAlign::Center,
            _ => TextAlign::Left,
        },
        underline: false,
        width: None,
        along: None,
        runs: Vec::new(),
        measured: (0.0, 0.0),
        options: Default::default(),
    };
    // The anchor is on the first baseline.
    let place = Affine::new(m) * Affine::translate((0.0, -size * 0.95));
    Some((spec, color, place))
}

/// The document a PSD file describes, and what could not be carried over.
pub fn import_psd(bytes: &[u8]) -> Result<(Document, Vec<String>), Error> {
    parse(bytes).ok_or_else(|| Error("The Photoshop file could not be read.".into()))
}

fn parse(bytes: &[u8]) -> Option<(Document, Vec<String>)> {
    let mut r = Reader(bytes);
    if r.take(4)? != b"8BPS" || r.u16()? != 1 {
        return None;
    }
    r.take(6)?;
    let channel_count = usize::from(r.u16()?);
    let (height, width) = (r.u32()?, r.u32()?);
    let (depth, mode) = (r.u16()?, r.u16()?);
    if width == 0
        || height == 0
        || width > MAX_SIDE
        || height > MAX_SIDE
        || !matches!(depth, 8 | 16)
        || !matches!(mode, 1 | 3 | 4)
        || channel_count > 56
    {
        return None;
    }
    r.section()?;
    r.section()?;
    let mut masks = r.section()?;
    let mut warnings = BTreeSet::new();
    let mut document = Document::new(width.into(), height.into());
    document.background = Color::CLEAR;
    let mut layers = Vec::new();
    let mut info = masks.section().unwrap_or(Reader(&[]));
    if info.0.len() >= 2 {
        let count = usize::from(info.i16()?.unsigned_abs());
        if count > MOST_LAYERS {
            return None;
        }
        for _ in 0..count {
            layers.push(record(&mut info)?);
        }
    }
    let mut budget = MOST_PIXELS;
    // Objects of the groups being built, the outermost first.
    let mut groups: Vec<Vec<Arc<Node>>> = vec![Vec::new()];
    for layer in &layers {
        let area = (layer.width as u64) * (layer.height as u64);
        budget = budget.checked_sub(area)?;
        let mut planes: [Option<Vec<u8>>; 4] = [None, None, None, None];
        let (mut alpha, mut user_mask) = (None, None);
        for &(id, length) in &layer.channels {
            let mut data = Reader(info.take(length)?);
            let (w, h) = match (id, layer.mask) {
                (-2, Some((_, _, w, h, _))) => {
                    budget = budget.checked_sub((w as u64) * (h as u64))?;
                    (w, h)
                }
                (-3, _) => continue,
                _ => (layer.width, layer.height),
            };
            if w == 0 || h == 0 {
                continue;
            }
            let Some(plane) = channel(&mut data, w, h, depth) else {
                warnings.insert("layers stored in a compression Flare does not read");
                continue;
            };
            match id {
                0..=3 => planes[id as usize] = Some(plane),
                -1 => alpha = Some(plane),
                -2 => user_mask = Some(plane),
                _ => {}
            }
        }
        match layer.section {
            3 => {
                if groups.len() <= 20 {
                    groups.push(Vec::new());
                }
                continue;
            }
            1 | 2 => {
                if groups.len() > 1 {
                    let children = groups.pop()?;
                    let mut node = document.new_node(
                        &layer.name,
                        Content::Group {
                            children,
                            layer: false,
                        },
                    );
                    node.visible = !layer.hidden;
                    node.opacity = f64::from(layer.opacity) / 255.0;
                    groups.last_mut()?.push(Arc::new(node));
                }
                continue;
            }
            _ => {}
        }
        let text = layer.text.and_then(text_of);
        let mut node = if let Some((spec, color, place)) = text {
            let style = Style {
                fill: Some(Paint::solid(color)),
                stroke: None,
            };
            let mut node = document.new_node(&layer.name, Content::Text { text: spec, style });
            node.transform = place;
            warnings.insert("some text settings (check text layers)");
            node
        } else {
            if layer.width == 0 || layer.height == 0 {
                warnings.insert("adjustment or empty layers");
                continue;
            }
            let (w, h) = (layer.width as u32, layer.height as u32);
            let mut rgba = Vec::with_capacity(layer.width * layer.height * 4);
            for i in 0..layer.width * layer.height {
                let [red, green, blue] = rgb(mode, &planes, i);
                let a = alpha.as_ref().and_then(|a| a.get(i)).copied();
                rgba.extend([red, green, blue, a.unwrap_or(255)]);
            }
            let content = Content::Bitmap {
                width: w,
                height: h,
                pixels: Raster::from_rgba(w, h, &rgba),
            };
            let mut node = document.new_node(&layer.name, content);
            node.transform = Affine::translate((f64::from(layer.left), f64::from(layer.top)));
            node
        };
        if let (Some(values), Some((top, left, w, h, outside))) = (user_mask, layer.mask)
            && matches!(node.content, Content::Bitmap { .. })
            && let Some(mut mask) = node.own_box().and_then(|b| Mask::new(b, 0.0))
        {
            let (mw, mh) = (mask.pixels.width(), mask.pixels.height());
            let dx = i64::from(left) - i64::from(layer.left);
            let dy = i64::from(top) - i64::from(layer.top);
            mask.pixels.update(0, 0, mw, mh, |x, y, pixel| {
                let (x, y) = (i64::from(x) - dx, i64::from(y) - dy);
                let shown = if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                    values.get(y as usize * w + x as usize).copied()
                } else {
                    None
                };
                pixel[3] = 255 - shown.unwrap_or(outside);
            });
            node.mask = Some(mask);
        }
        node.visible = !layer.hidden;
        node.opacity = f64::from(layer.opacity) / 255.0;
        match BLENDS.iter().find(|b| *b.0 == layer.blend) {
            Some(b) => node.blend = b.1,
            None => {
                warnings.insert("some blend modes (shown as Normal)");
            }
        }
        if layer.clipped {
            warnings.insert("clipping layers (shown unclipped)");
        }
        groups.last_mut()?.push(Arc::new(node));
    }
    // Groups the file never closed join their parent.
    while groups.len() > 1 {
        let open = groups.pop()?;
        groups.last_mut()?.extend(open);
    }
    let mut top = groups.pop()?;
    if top.is_empty() {
        // No layers: the flat picture.
        let (w, h) = (width as usize, height as usize);
        budget.checked_sub(w as u64 * h as u64)?;
        let compression = r.u16()?;
        let sample = usize::from(depth / 8);
        let row = w * sample;
        let mut counts = Vec::new();
        if compression == 1 {
            for _ in 0..h * channel_count {
                counts.push(usize::from(r.u16()?));
            }
        } else if compression != 0 {
            return None;
        }
        let mut planes: [Option<Vec<u8>>; 4] = [None, None, None, None];
        let mut alpha = None;
        let colors = match mode {
            1 => 1,
            4 => 4,
            _ => 3,
        };
        for c in 0..channel_count.min(colors + 1) {
            let mut all = Vec::new();
            if compression == 1 {
                for &count in &counts[c * h..(c + 1) * h] {
                    unpack(r.take(count)?, row, &mut all);
                }
            } else {
                all = r.take(row * h)?.to_vec();
            }
            let plane: Vec<u8> = all.chunks_exact(sample).map(|s| s[0]).collect();
            if c < colors {
                planes[c] = Some(plane);
            } else {
                alpha = Some(plane);
            }
        }
        let mut rgba = Vec::with_capacity(w * h * 4);
        for i in 0..w * h {
            let [red, green, blue] = rgb(mode, &planes, i);
            let a = alpha.as_ref().and_then(|a| a.get(i)).copied();
            rgba.extend([red, green, blue, a.unwrap_or(255)]);
        }
        let content = Content::Bitmap {
            width,
            height,
            pixels: Raster::from_rgba(width, height, &rgba),
        };
        top.push(Arc::new(document.new_node("Background", content)));
    }
    let layer = document.layers[0].id;
    *document.children_mut(Some(layer))? = top;
    document.repair();
    Some((document, warnings.into_iter().map(String::from).collect()))
}

/// PackBits of one row.
fn pack(row: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < row.len() {
        let same = row[i..]
            .iter()
            .take(128)
            .take_while(|&&b| b == row[i])
            .count();
        if same >= 3 {
            out.extend([(1 - same as i32) as u8, row[i]]);
            i += same;
            continue;
        }
        // Literal bytes up to the next run of three.
        let mut n = 0;
        while i + n < row.len()
            && n < 128
            && !(i + n + 2 < row.len()
                && row[i + n] == row[i + n + 1]
                && row[i + n] == row[i + n + 2])
        {
            n += 1;
        }
        out.push((n - 1) as u8);
        out.extend_from_slice(&row[i..i + n]);
        i += n;
    }
}

/// A channel as compression 1: the row lengths, then the rows.
fn packed(plane: &[u8], width: usize) -> (Vec<u8>, Vec<u8>) {
    let (mut counts, mut data) = (Vec::new(), Vec::new());
    for row in plane.chunks(width.max(1)) {
        let before = data.len();
        pack(row, &mut data);
        counts.extend(((data.len() - before) as u16).to_be_bytes());
    }
    (counts, data)
}

/// One layer to write. A group is written as its closing mark, its layers and its heading.
pub(crate) struct Written {
    pub name: String,
    /// Where on the canvas, with its pixels.
    pub at: (i32, i32),
    pub pixels: Option<Pixels>,
    pub blend: Blend,
    pub opacity: f64,
    pub visible: bool,
    /// 0 a layer, 1 a group's heading, 3 a group's closing mark.
    pub section: u32,
}

fn push_block(out: &mut Vec<u8>, key: &[u8; 4], data: &[u8]) {
    out.extend(b"8BIM");
    out.extend(key);
    out.extend((data.len() as u32 + data.len() as u32 % 2).to_be_bytes());
    out.extend(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
}

/// A PSD with these layers, bottom first, and the flat picture.
pub(crate) fn write(layers: &[Written], flat: &Pixels) -> Vec<u8> {
    let mut out = b"8BPS".to_vec();
    out.extend(1u16.to_be_bytes());
    out.extend([0; 6]);
    out.extend(4u16.to_be_bytes());
    out.extend(flat.height.to_be_bytes());
    out.extend(flat.width.to_be_bytes());
    out.extend(8u16.to_be_bytes());
    out.extend(3u16.to_be_bytes());
    out.extend([0; 8]);
    let mut records = Vec::new();
    let mut images = Vec::new();
    records.extend((layers.len() as i16).to_be_bytes());
    for layer in layers {
        let (w, h) = layer
            .pixels
            .as_ref()
            .map_or((0, 0), |p| (p.width, p.height));
        let (x, y) = layer.at;
        for v in [y, x, y + h as i32, x + w as i32] {
            records.extend(v.to_be_bytes());
        }
        records.extend(4u16.to_be_bytes());
        for id in [-1i16, 0, 1, 2] {
            let start = images.len();
            images.extend(1u16.to_be_bytes());
            if let Some(p) = &layer.pixels {
                let k = if id < 0 { 3 } else { id as usize };
                let plane: Vec<u8> = p.rgba.iter().skip(k).step_by(4).copied().collect();
                let (counts, data) = packed(&plane, p.width as usize);
                images.extend(counts);
                images.extend(data);
            }
            records.extend(id.to_be_bytes());
            records.extend(((images.len() - start) as u32).to_be_bytes());
        }
        records.extend(b"8BIM");
        let key = BLENDS
            .iter()
            .find(|b| b.1 == layer.blend)
            .map_or(b"norm", |b| b.0);
        records.extend(key);
        records.push((layer.opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
        records.push(0);
        records.push(if layer.visible { 0 } else { 2 });
        records.push(0);
        let mut extra = vec![0; 8];
        let short: String = layer.name.chars().filter(char::is_ascii).take(63).collect();
        extra.push(short.len() as u8);
        extra.extend(short.bytes());
        extra.resize(extra.len() + (4 - (short.len() + 1) % 4) % 4, 0);
        let units: Vec<u16> = layer.name.encode_utf16().take(255).collect();
        let mut unicode = (units.len() as u32).to_be_bytes().to_vec();
        unicode.extend(units.iter().flat_map(|u| u.to_be_bytes()));
        push_block(&mut extra, b"luni", &unicode);
        if layer.section != 0 {
            push_block(&mut extra, b"lsct", &layer.section.to_be_bytes());
        }
        records.extend((extra.len() as u32).to_be_bytes());
        records.extend(extra);
    }
    records.extend(images);
    if records.len() % 2 == 1 {
        records.push(0);
    }
    out.extend((records.len() as u32 + 8).to_be_bytes());
    out.extend((records.len() as u32).to_be_bytes());
    out.extend(records);
    out.extend([0; 4]);
    out.extend(1u16.to_be_bytes());
    let (mut all_counts, mut all_data) = (Vec::new(), Vec::new());
    for k in 0..4 {
        let plane: Vec<u8> = flat.rgba.iter().skip(k).step_by(4).copied().collect();
        let (counts, data) = packed(&plane, flat.width as usize);
        all_counts.extend(counts);
        all_data.extend(data);
    }
    out.extend(all_counts);
    out.extend(all_data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_model::kurbo::Rect;

    fn square(at: (i32, i32), color: [u8; 4], name: &str, section: u32) -> Written {
        Written {
            name: name.into(),
            at,
            pixels: (section == 0).then(|| Pixels {
                width: 5,
                height: 3,
                rgba: color.repeat(15),
            }),
            blend: Blend::Multiply,
            opacity: 0.6,
            visible: true,
            section,
        }
    }

    fn file() -> Vec<u8> {
        let layers = [
            square((0, 0), [1, 2, 3, 255], "Back", 0),
            square((0, 0), [0; 4], "</group>", 3),
            square((2, 1), [9, 8, 7, 200], "Слой", 0),
            square((0, 0), [0; 4], "Folder", 1),
        ];
        let flat = Pixels {
            width: 10,
            height: 8,
            rgba: [5, 6, 7, 255].repeat(80),
        };
        write(&layers, &flat)
    }

    #[test]
    fn layers_and_groups_come_back() {
        let (d, warnings) = import_psd(&file()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((d.width, d.height), (10.0, 8.0));
        let [back, group] = d.layers[0].children() else {
            unreachable!("two objects")
        };
        assert_eq!((back.name.as_str(), back.blend), ("Back", Blend::Multiply));
        assert_eq!(group.name, "Folder");
        let inner = &group.children()[0];
        assert_eq!(inner.name, "Слой");
        assert_eq!(
            inner.bounds(Affine::IDENTITY),
            Some(Rect::new(2.0, 1.0, 7.0, 4.0))
        );
        let Content::Bitmap { pixels, .. } = &inner.content else {
            unreachable!("a bitmap")
        };
        assert_eq!(pixels.get(4, 2), [9, 8, 7, 200]);
        assert!((inner.opacity - 0.6).abs() < 0.01);
    }

    #[test]
    fn packing_round_trips() {
        for row in [
            vec![],
            vec![1],
            vec![7; 500],
            (0..300).map(|i| (i / 3) as u8).collect(),
            vec![1, 2, 2, 3, 3, 3, 4],
        ] {
            let mut packed = Vec::new();
            pack(&row, &mut packed);
            let mut back = Vec::new();
            unpack(&packed, row.len(), &mut back);
            assert_eq!(back, row);
        }
    }

    #[test]
    fn damaged_files_are_refused_or_survive() {
        let good = file();
        for at in 0..good.len() {
            for with in [0u8, 1, 0x7f, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[at] = with;
                let _ = import_psd(&bad);
            }
            let _ = import_psd(&good[..at]);
        }
    }
}
