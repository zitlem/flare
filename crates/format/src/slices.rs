//! Slices as a web page: an HTML table that puts the whole page back together, or one sprite
//! sheet with the CSS that shows each slice from it.

use crate::prototype::{area_link, escape, pages, target};
use crate::{Error, File, Pixels};
use flare_model::kurbo::Rect;
use flare_model::{Document, Optimize, Slice};
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Most cells in the table's grid.
const MOST_CELLS: usize = 250_000;

/// A part of the page that becomes one picture: its cells and which slice covers it.
struct Piece {
    column: usize,
    row: usize,
    across: usize,
    down: usize,
    slice: Option<usize>,
}

/// A name that is safe as a file name and as a CSS class.
fn safe(name: &str, used: &mut BTreeSet<String>) -> String {
    let mut base: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(60)
        .collect();
    if !base.chars().next().is_some_and(char::is_alphabetic) {
        base.insert(0, 's');
    }
    let mut out = base.clone();
    let mut n = 2;
    while !used.insert(out.to_lowercase()) {
        out = format!("{base}-{n}");
        n += 1;
    }
    out
}

/// Each slice's part of the canvas, in whole pixels.
fn areas(document: &Document) -> Vec<(usize, Rect)> {
    let canvas = document.canvas();
    document
        .slices
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.hotspot)
        .filter_map(|(i, s)| {
            let a = s.area.intersect(canvas).round();
            (a.width() >= 1.0 && a.height() >= 1.0).then_some((i, a))
        })
        .collect()
}

fn cuts(length: f64, edges: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut out: Vec<f64> = edges.chain([0.0, length.round()]).collect();
    out.sort_by(f64::total_cmp);
    out.dedup();
    out
}

/// Cuts the page along every slice edge and joins the cells back into as few pieces as come
/// easily. Where slices overlap, the later one (in front) wins.
/// The cut lines across and down, and the pieces between them.
struct Grid {
    xs: Vec<f64>,
    ys: Vec<f64>,
    pieces: Vec<Piece>,
}

fn pieces(document: &Document) -> Result<Grid, Error> {
    let areas = areas(document);
    let xs = cuts(document.width, areas.iter().flat_map(|(_, a)| [a.x0, a.x1]));
    let ys = cuts(
        document.height,
        areas.iter().flat_map(|(_, a)| [a.y0, a.y1]),
    );
    let (columns, rows) = (xs.len() - 1, ys.len() - 1);
    if columns.saturating_mul(rows) > MOST_CELLS {
        return Err(Error("There are too many slice edges for a table.".into()));
    }
    let mut owner = vec![None; columns * rows];
    for (i, area) in &areas {
        for row in 0..rows {
            for column in 0..columns {
                if xs[column] >= area.x0
                    && xs[column + 1] <= area.x1
                    && ys[row] >= area.y0
                    && ys[row + 1] <= area.y1
                {
                    owner[row * columns + column] = Some(*i);
                }
            }
        }
    }
    let mut taken = vec![false; columns * rows];
    let mut out = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            let at = row * columns + column;
            if taken[at] {
                continue;
            }
            let slice = owner[at];
            let free = |c: usize, r: usize, taken: &[bool]| {
                !taken[r * columns + c] && owner[r * columns + c] == slice
            };
            let mut across = 1;
            while column + across < columns && free(column + across, row, &taken) {
                across += 1;
            }
            let mut down = 1;
            while row + down < rows
                && (column..column + across).all(|c| free(c, row + down, &taken))
            {
                down += 1;
            }
            for r in row..row + down {
                for c in column..column + across {
                    taken[r * columns + c] = true;
                }
            }
            out.push(Piece {
                column,
                row,
                across,
                down,
                slice,
            });
        }
    }
    Ok(Grid {
        xs,
        ys,
        pieces: out,
    })
}

fn ending(format: &str) -> &str {
    match format {
        "png8" => "png",
        "agif" => "gif",
        other => other,
    }
}

/// Links and page files of the current document.
fn link(document: &Document, slice: &Slice) -> Option<String> {
    target(&slice.link, &pages(document))
}

/// An HTML table that shows the page from one picture per piece. `picture` writes one part of
/// the page with the given settings, or the usual ones.
pub fn html_table(
    document: &Document,
    usual: &Optimize,
    mut picture: impl FnMut(Rect, &Optimize) -> Result<Vec<u8>, Error>,
) -> Result<Vec<File>, Error> {
    let Grid { xs, ys, pieces } = pieces(document)?;
    let mut used = BTreeSet::new();
    let mut files = Vec::new();
    let (width, height) = (xs[xs.len() - 1], ys[ys.len() - 1]);
    let mut html = format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n\
         <style>\nbody {{ margin: 0; }}\ntable {{ border-collapse: collapse; table-layout: fixed; \
         width: {width}px; height: {height}px; }}\ntd {{ padding: 0; line-height: 0; }}\n\
         img {{ display: block; border: 0; }}\n.page {{ position: relative; width: {width}px; }}\n\
         .page > a {{ position: absolute; }}\n</style>\n</head>\n<body>\n<div class=\"page\">\n<table>\n<colgroup>\n",
        escape(&document.page_name),
    );
    for pair in xs.windows(2) {
        let _ = writeln!(html, "<col style=\"width:{}px\">", pair[1] - pair[0]);
    }
    html.push_str("</colgroup>\n");
    let mut next = 0;
    for row in 0..ys.len() - 1 {
        let _ = writeln!(html, "<tr style=\"height:{}px\">", ys[row + 1] - ys[row]);
        while let Some(piece) = pieces.get(next).filter(|p| p.row == row) {
            next += 1;
            let area = Rect::new(
                xs[piece.column],
                ys[piece.row],
                xs[piece.column + piece.across],
                ys[piece.row + piece.down],
            );
            let slice = piece.slice.and_then(|i| document.slices.get(i));
            let name = match slice {
                Some(s) => safe(&s.name, &mut used),
                None => safe(
                    &format!("space-{}-{}", piece.row + 1, piece.column + 1),
                    &mut used,
                ),
            };
            let options = slice.and_then(|s| s.optimize.as_ref()).unwrap_or(usual);
            let file = format!("{name}.{}", ending(&options.format));
            files.push((file.clone(), picture(area, options)?));
            let mut cell = format!(
                "<img src=\"{file}\" width=\"{}\" height=\"{}\" alt=\"{}\">",
                area.width(),
                area.height(),
                escape(slice.map_or("", |s| if s.alt.is_empty() {
                    s.name.as_str()
                } else {
                    s.alt.as_str()
                })),
            );
            if let Some((to, opens)) =
                slice.and_then(|s| Some((link(document, s)?, s.target.as_str())))
            {
                let opens = if opens.is_empty() {
                    String::new()
                } else {
                    format!(" target=\"{}\" rel=\"noopener\"", escape(opens))
                };
                cell = format!("<a href=\"{}\"{opens}>{cell}</a>", escape(&to));
            }
            let mut span = String::new();
            if piece.across > 1 {
                let _ = write!(span, " colspan=\"{}\"", piece.across);
            }
            if piece.down > 1 {
                let _ = write!(span, " rowspan=\"{}\"", piece.down);
            }
            let _ = writeln!(html, "<td{span}>{cell}</td>");
        }
        html.push_str("</tr>\n");
    }
    html.push_str("</table>\n");
    // Hotspots lie over the table without cutting it.
    for spot in document.slices.iter().filter(|s| s.hotspot) {
        if let Some(to) = link(document, spot) {
            let _ = writeln!(
                html,
                "{}",
                area_link(
                    &to,
                    &spot.name,
                    &spot.alt,
                    &spot.target,
                    spot.area.intersect(document.canvas()),
                    (width, height),
                )
            );
        }
    }
    html.push_str("</div>\n</body>\n</html>\n");
    files.insert(0, ("index.html".into(), html.into_bytes()));
    Ok(files)
}

/// All slices packed into `sprites.png`, with `sprites.css` and a page showing each one.
/// `picture` draws one part of the page.
pub fn sprites(
    document: &Document,
    mut picture: impl FnMut(Rect) -> Result<Pixels, Error>,
) -> Result<Vec<File>, Error> {
    /// Clear pixels between sprites, so that scaled pages do not bleed.
    const GAP: u32 = 2;
    let mut parts = Vec::new();
    for (i, area) in areas(document) {
        parts.push((i, picture(area)?));
    }
    if parts.is_empty() {
        return Err(Error("There are no slices.".into()));
    }
    // Rows of similar heights: tallest first, as wide as a square of all of them would be.
    parts.sort_by_key(|p| (std::cmp::Reverse(p.1.height), p.0));
    let area: u64 = parts
        .iter()
        .map(|p| u64::from(p.1.width + GAP) * u64::from(p.1.height + GAP))
        .sum();
    let widest = parts.iter().map(|p| p.1.width).max().unwrap_or(1);
    let wrap = widest.max(area.isqrt().min(u64::from(crate::MAX_SIDE)) as u32);
    let mut places = Vec::new();
    let (mut x, mut y, mut tall, mut width) = (0, 0, 0, 0);
    for (_, p) in &parts {
        if x > 0 && x + p.width > wrap {
            (x, y, tall) = (0, y + tall + GAP, 0);
        }
        places.push((x, y));
        width = width.max(x + p.width);
        tall = tall.max(p.height);
        x += p.width + GAP;
    }
    let height = y + tall;
    if height > crate::MAX_SIDE || u64::from(width) * u64::from(height) > flare_render::MAX_AREA {
        return Err(Error("The slices do not fit in one picture.".into()));
    }
    let mut sheet = vec![0u8; width as usize * height as usize * 4];
    for ((_, p), &(x, y)) in parts.iter().zip(&places) {
        for (row, line) in p.rgba.chunks_exact(p.width as usize * 4).enumerate() {
            let at = ((y as usize + row) * width as usize + x as usize) * 4;
            sheet[at..at + line.len()].copy_from_slice(line);
        }
    }
    let mut used = BTreeSet::new();
    let mut css = String::from(
        ".sprite { display: inline-block; background: url(sprites.png) no-repeat; }\n",
    );
    let mut body = String::new();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by_key(|&k| parts[k].0);
    for k in order {
        let (i, p) = &parts[k];
        let (x, y) = places[k];
        let Some(slice) = document.slices.get(*i) else {
            continue;
        };
        let name = safe(&slice.name, &mut used);
        let _ = writeln!(
            css,
            ".sprite-{name} {{ width: {}px; height: {}px; background-position: -{x}px -{y}px; }}",
            p.width, p.height
        );
        let mut shown = format!(
            "<span class=\"sprite sprite-{name}\" role=\"img\" aria-label=\"{}\"></span>",
            escape(&slice.name)
        );
        if let Some(to) = link(document, slice) {
            shown = format!("<a href=\"{}\">{shown}</a>", escape(&to));
        }
        let _ = writeln!(body, "{shown}");
    }
    let html = format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>Sprites</title>\n\
         <link rel=\"stylesheet\" href=\"sprites.css\">\n</head>\n<body>\n{body}</body>\n</html>\n"
    );
    let sheet = Pixels {
        width,
        height,
        rgba: sheet,
    };
    Ok(vec![
        ("sprites.png".into(), crate::png(&sheet)?),
        ("sprites.css".into(), css.into_bytes()),
        ("sprites.html".into(), html.into_bytes()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Document {
        let mut d = Document::new(100.0, 60.0);
        for (name, area, link) in [
            (
                "home button",
                Rect::new(10.0, 10.0, 40.0, 30.0),
                "https://example.com/?a=1&b=2",
            ),
            (
                "bad/../name",
                Rect::new(50.0, 0.0, 100.0, 60.0),
                "javascript:alert(1)",
            ),
        ] {
            d.slices.push(Slice {
                name: name.into(),
                area,
                link: link.into(),
                optimize: None,
                hotspot: false,
                alt: String::new(),
                target: String::new(),
                over: None,
            });
        }
        d
    }

    #[test]
    fn the_table_covers_the_whole_page_once() {
        let d = page();
        let mut covered = 0.0;
        let files = html_table(&d, &Optimize::default(), |area, _| {
            covered += area.area();
            Ok(Vec::new())
        })
        .unwrap();
        assert_eq!(covered, 6000.0);
        let html = String::from_utf8(files[0].1.clone()).unwrap();
        assert!(html.contains("href=\"https://example.com/?a=1&amp;b=2\""));
        assert!(!html.contains("javascript:"));
        assert!(
            files.iter().all(|f| !f.0.contains("..")),
            "names are cleaned"
        );
    }

    #[test]
    fn sprites_hold_every_slice_at_its_place() {
        let d = page();
        let files = sprites(&d, |area| {
            let (width, height) = (area.width() as u32, area.height() as u32);
            let value = area.x0 as u8;
            Ok(Pixels {
                width,
                height,
                rgba: vec![value; (width * height * 4) as usize],
            })
        })
        .unwrap();
        let sheet = crate::decode(files[0].1.clone()).unwrap();
        let css = String::from_utf8(files[1].1.clone()).unwrap();
        let line = css
            .lines()
            .find(|l| l.starts_with(".sprite-home-button"))
            .unwrap();
        let numbers: Vec<usize> = line
            .split("position: ")
            .nth(1)
            .unwrap()
            .split_whitespace()
            .filter_map(|w| w.trim_matches(|c: char| !c.is_ascii_digit()).parse().ok())
            .collect();
        let at = (numbers[1] * sheet.width as usize + numbers[0]) * 4;
        assert_eq!(sheet.rgba[at], 10);
    }
}
