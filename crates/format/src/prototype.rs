//! A clickable prototype: each page as an HTML file showing its picture, with the linked
//! slices as areas to click.

use crate::{Error, Pixels};
use flare_model::{Document, Slice};
use std::fmt::Write as _;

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
    area: flare_model::kurbo::Rect,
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
        let mut frames = Vec::new();
        for state in 0..page.state_count() {
            page.go_to_state(state);
            frames.push((picture(&page)?, page.delay));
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
             .page a {{ position: absolute; }}\n</style>\n</head>\n<body>\n<div class=\"page\">\n\
             <img src=\"{}\" alt=\"{}\">\n",
            escape(name),
            escape(&image),
            escape(name),
        );
        for Slice {
            area,
            link,
            alt,
            target: opens,
            ..
        } in &page.slices
        {
            if let Some(to) = target(link, &pages) {
                let _ = writeln!(html, "{}", area_link(&to, name, alt, opens, *area, (w, h)));
            }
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
