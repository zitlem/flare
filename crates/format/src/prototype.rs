//! A clickable prototype: each page as an HTML file showing its picture, with the linked
//! slices as areas to click.

use crate::{Error, Pixels};
use flare_model::kurbo::Rect;
use flare_model::{Color, Content, Document, Link, Node, NodeId, Shown, Slice};
use std::fmt::Write as _;
use std::sync::Arc;

/// One file to write: its name and contents.
pub type File = (String, Vec<u8>);

/// A file name from a page name: letters, digits and dashes.
fn slug(name: &str) -> String {
    let out: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_lowercase().next().unwrap_or(c)
            } else {
                '-'
            }
        })
        .take(60)
        .collect();
    let out = out
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if out.is_empty() { "page".into() } else { out }
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Where a link leads: a page by name, or a web or mail address. Anything that could run code
/// is left out.
pub(crate) fn target(link: &str, pages: &[(usize, String, String)]) -> Option<String> {
    let link = link.trim();
    if link.is_empty() {
        return None;
    }
    if let Some((_, _, file)) = pages.iter().find(|(_, name, _)| name == link) {
        return Some(format!("{file}.html"));
    }
    let lower = link.to_ascii_lowercase();
    let scheme = lower.split_once(':').map(|(s, _)| s);
    match scheme {
        None | Some("http" | "https" | "mailto" | "tel") => Some(link.to_string()),
        Some(_) => None,
    }
}

/// An invisible link over part of the page. Percentages keep it in place when the picture is
/// shrunk.
pub(crate) fn area_link(
    to: &str,
    title: &str,
    alt: &str,
    opens: &str,
    area: Rect,
    (w, h): (f64, f64),
) -> String {
    let mut extra = String::new();
    if !opens.is_empty() {
        let _ = write!(extra, " target=\"{}\" rel=\"noopener\"", escape(opens));
    }
    let label = if alt.is_empty() { title } else { alt };
    format!(
        "<a href=\"{}\" title=\"{}\"{extra} style=\"left:{:.3}%;top:{:.3}%;width:{:.3}%;height:{:.3}%\"></a>",
        escape(to),
        escape(label),
        area.x0 / w * 100.0,
        area.y0 / h * 100.0,
        area.width() / w * 100.0,
        area.height() / h * 100.0,
    )
}

/// The buttons of the current page: number, place on the canvas and link.
fn buttons(document: &Document) -> Vec<(NodeId, Rect, Link)> {
    fn walk(nodes: &[Arc<Node>], document: &Document, out: &mut Vec<(NodeId, Rect, Link)>) {
        for node in nodes.iter().filter(|n| n.visible) {
            if let (Some(link), Content::Instance { symbol, .. }) = (&node.button, &node.content) {
                // Room for every state.
                let to_world = document.world_transform(node.id);
                let area = (0..3)
                    .filter_map(|i| document.symbol_state(*symbol, i))
                    .flatten()
                    .filter_map(|n| n.bounds(to_world))
                    .reduce(|a, b| a.union(b));
                if let Some(area) = area {
                    let area = area.inflate(4.0, 4.0).intersect(document.canvas()).expand();
                    if area.width() >= 1.0 && area.height() >= 1.0 {
                        out.push((node.id, area, link.clone()));
                    }
                }
                continue;
            }
            walk(node.children(), document, out);
        }
    }
    let mut out = Vec::new();
    walk(&document.layers, document, &mut out);
    out.truncate(200);
    out
}

/// A drawing of just one state of one button, cut to its place.
fn button_picture(page: &Document, id: NodeId, state: usize, area: Rect) -> Option<Document> {
    let mut node = page.node(id)?.clone();
    let Content::Instance { symbol, shown } = &mut node.content else {
        return None;
    };
    *shown = Shown(Arc::new(page.symbol_state(*symbol, state)?));
    node.transform = page.world_transform(id);
    let mut alone = page.clone();
    alone.background = Color::CLEAR;
    alone.set_master(false);
    let layer = Node::new(u64::MAX, "Button", Content::layer(vec![Arc::new(node)]));
    alone.layers = vec![Arc::new(layer)];
    Some(crate::cropped(&alone, area))
}

fn rollover_html(
    to: Option<&str>,
    title: &str,
    opens: &str,
    area: Rect,
    (w, h): (f64, f64),
    pictures: &[(&str, String)],
) -> String {
    let style = format!(
        "left:{:.3}%;top:{:.3}%;width:{:.3}%;height:{:.3}%",
        area.x0 / w * 100.0,
        area.y0 / h * 100.0,
        area.width() / w * 100.0,
        area.height() / h * 100.0,
    );
    let mut inside = String::new();
    // Up goes last, so that the style sheet can reach it from the one before.
    for wanted in ["over", "down", "up"] {
        if let Some((class, name)) = pictures.iter().find(|p| p.0 == wanted) {
            let alt = if *class == "up" {
                escape(title)
            } else {
                String::new()
            };
            let _ = write!(
                inside,
                "<img class=\"{class}\" src=\"{}\" alt=\"{alt}\">",
                escape(name)
            );
        }
    }
    let mut extra = String::new();
    if !opens.is_empty() {
        let _ = write!(extra, " target=\"{}\" rel=\"noopener\"", escape(opens));
    }
    match to {
        Some(to) => format!(
            "<a class=\"roll\" href=\"{}\" title=\"{}\"{extra} style=\"{style}\">{inside}</a>\n",
            escape(to),
            escape(title)
        ),
        None => format!(
            "<span class=\"roll\" tabindex=\"0\" title=\"{}\" style=\"{style}\">{inside}</span>\n",
            escape(title)
        ),
    }
}

/// The pages that become files: number, name and file name without ending. Symbols and the
/// master page are not pages of the prototype.
pub(crate) fn pages(document: &Document) -> Vec<(usize, String, String)> {
    let mut used = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for (i, (name, master, symbol)) in document.page_list().into_iter().enumerate() {
        if master || symbol {
            continue;
        }
        let base = if out.is_empty() {
            "index".into()
        } else {
            slug(&name)
        };
        let mut file = base.clone();
        let mut n = 2;
        while !used.insert(file.clone()) {
            file = format!("{base}-{n}");
            n += 1;
        }
        out.push((i, name, file));
    }
    out
}

/// The files of a prototype. `picture` draws one state of one page; pages with several states
/// become animations. `scale` is how many picture pixels there are to a canvas pixel.
pub fn prototype(
    document: &Document,
    mut picture: impl FnMut(&Document) -> Result<Pixels, Error>,
) -> Result<Vec<File>, Error> {
    let pages = pages(document);
    let mut files = Vec::new();
    for (index, name, file) in &pages {
        let mut page = document.clone();
        page.go_to_page(*index);
        // Buttons are drawn apart, so the page's picture leaves them out.
        let buttons = buttons(&page);
        let without = |mut page: Document| {
            for (id, ..) in &buttons {
                page.update(*id, |n| n.visible = false);
            }
            page
        };
        // With rollovers the states are not an animation but the pictures to roll over to.
        let rollover = page.slices.iter().any(|s| s.over.is_some());
        let states = if rollover { 1 } else { page.state_count() };
        let mut frames = Vec::new();
        for state in 0..states {
            page.go_to_state(state);
            frames.push((picture(&without(page.clone()))?, page.delay));
        }
        let (bytes, ending) = match frames.as_slice() {
            [(only, _)] => (crate::png(only)?, "png"),
            _ => (crate::animation(&frames, &Default::default())?, "gif"),
        };
        let image = format!("{file}.{ending}");
        page.go_to_state(0);
        let (w, h) = (page.width, page.height);
        let mut html = format!(
            "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <title>{}</title>\n<style>\nbody {{ margin: 0; display: flex; justify-content: center; }}\n\
             .page {{ position: relative; width: {w}px; max-width: 100%; }}\n\
             .page img {{ display: block; width: 100%; }}\n\
             .page a, .page .roll {{ position: absolute; }}\n\
             .page .roll img {{ position: absolute; left: 0; top: 0; height: 100%; }}\n\
             .page .roll .over, .page .roll .down {{ visibility: hidden; }}\n\
             .page .roll:hover .over, .page .roll:focus .over {{ visibility: visible; }}\n\
             .page .roll:hover .up:not(:only-child), .page .roll:active .over ~ .up {{ visibility: hidden; }}\n\
             .page .roll:active .down {{ visibility: visible; }}\n</style>\n</head>\n<body>\n<div class=\"page\">\n\
             <img src=\"{}\" alt=\"{}\">\n",
            escape(name),
            escape(&image),
            escape(name),
        );
        for Slice {
            over,
            area,
            link,
            alt,
            target: opens,
            ..
        } in &page.slices
        {
            if over.is_none()
                && let Some(to) = target(link, &pages)
            {
                let _ = writeln!(html, "{}", area_link(&to, name, alt, opens, *area, (w, h)));
            }
        }
        page.go_to_state(0);
        let mut rolls = 0;
        // Buttons: a picture for each state, swapped by the style sheet alone.
        for (id, area, link) in &buttons {
            rolls += 1;
            let mut names = Vec::new();
            for (state, class) in ["up", "over", "down"].into_iter().enumerate() {
                let Some(drawn) = button_picture(&page, *id, state, *area) else {
                    continue;
                };
                let name = format!("{file}-button{rolls}-{class}.png");
                files.push((name.clone(), crate::png(&picture(&drawn)?)?));
                names.push((class, name));
            }
            let to = target(&link.link, &pages);
            let title = if link.alt.is_empty() {
                "Button"
            } else {
                &link.alt
            };
            html.push_str(&rollover_html(
                to.as_deref(),
                title,
                &link.target,
                *area,
                (w, h),
                &names,
            ));
        }
        // Slice rollovers: another state's picture of the same part of the page.
        for slice in page.slices.clone() {
            let Some(over) = slice.over.map(|v| v as usize) else {
                continue;
            };
            if over >= page.state_count() {
                continue;
            }
            rolls += 1;
            let mut other = page.clone();
            other.go_to_state(over);
            let area = slice.area.intersect(page.canvas());
            let name = format!("{file}-roll{rolls}.png");
            files.push((
                name.clone(),
                crate::png(&picture(&crate::cropped(&without(other), area))?)?,
            ));
            let to = target(&slice.link, &pages);
            html.push_str(&rollover_html(
                to.as_deref(),
                &slice.alt,
                &slice.target,
                area,
                (w, h),
                &[("over", name)],
            ));
        }
        html.push_str("</div>\n</body>\n</html>\n");
        files.push((format!("{file}.html"), html.into_bytes()));
        files.push((image, bytes));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_model::kurbo::Rect;

    #[test]
    fn pages_become_files_with_areas_that_lead_to_them() {
        let mut d = Document::new(200.0, 100.0);
        d.add_page();
        d.rename_page("About <us>".into());
        d.go_to_page(0);
        for link in [
            "About <us>",
            "https://example.com/?a=1&b=2",
            "javascript:x()",
        ] {
            d.slices.push(Slice {
                name: "go".into(),
                area: Rect::new(20.0, 10.0, 60.0, 30.0),
                link: link.into(),
                optimize: None,
                hotspot: false,
                alt: String::new(),
                target: String::new(),
                over: None,
            });
        }
        let blank = |d: &Document| {
            Ok(Pixels {
                width: 2,
                height: 1,
                rgba: vec![d.page_index() as u8; 8],
            })
        };
        let files = prototype(&d, blank).unwrap();
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(
            names,
            ["index.html", "index.png", "about-us.html", "about-us.png"]
        );
        let first = String::from_utf8(files[0].1.clone()).unwrap();
        assert!(first.contains("href=\"about-us.html\""));
        assert!(first.contains("href=\"https://example.com/?a=1&amp;b=2\""));
        assert!(first.contains("left:10.000%;top:10.000%;width:20.000%;height:20.000%"));
        assert!(!first.contains("javascript"));
        assert_eq!(first.matches("<a ").count(), 2);
    }
}
