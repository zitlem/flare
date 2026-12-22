//! The object tree inside a Fireworks file: a run of fields, each a four-letter tag and a value
//! in braces. The tag's last letter says what kind of value it is; `v` holds more fields and `s`
//! a counted UTF-16 string. Everything else is plain text.

use std::io::Read as _;

/// Larger inflated trees than this are refused.
const MOST_BYTES: u64 = 256 << 20;
/// Deeper nesting than this is refused.
const DEEPEST: usize = 64;
/// More fields than this are refused.
const MOST_FIELDS: usize = 4_000_000;

#[derive(Debug)]
pub(crate) enum Value {
    Text(String),
    List(Vec<Field>),
}

#[derive(Debug)]
pub(crate) struct Field {
    /// The three letters before the type letter.
    pub tag: [u8; 3],
    pub value: Value,
}

/// The fields of one list, looked up by their three letters.
#[derive(Debug, Clone, Copy)]
pub(crate) struct List<'a>(pub &'a [Field]);

impl<'a> List<'a> {
    fn find(self, tag: &str) -> Option<&'a Value> {
        self.0
            .iter()
            .find(|f| f.tag == tag.as_bytes())
            .map(|f| &f.value)
    }

    pub fn text(self, tag: &str) -> Option<&'a str> {
        match self.find(tag)? {
            Value::Text(text) => Some(text),
            Value::List(_) => None,
        }
    }

    pub fn list(self, tag: &str) -> Option<List<'a>> {
        match self.find(tag)? {
            Value::List(fields) => Some(List(fields)),
            Value::Text(_) => None,
        }
    }

    /// Every list in here with this tag, in order.
    pub fn lists(self, tag: &'static str) -> impl Iterator<Item = List<'a>> {
        self.0.iter().filter_map(move |f| match &f.value {
            Value::List(fields) if f.tag == tag.as_bytes() => Some(List(fields)),
            _ => None,
        })
    }

    /// Every list in here with its tag, in order.
    pub fn children(self) -> impl DoubleEndedIterator<Item = (&'a [u8; 3], List<'a>)> {
        self.0.iter().filter_map(|f| match &f.value {
            Value::List(fields) => Some((&f.tag, List(fields))),
            Value::Text(_) => None,
        })
    }

    /// A decimal number.
    pub fn number(self, tag: &str) -> Option<f64> {
        self.text(tag)?
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
    }

    /// A whole number, which is written in hexadecimal.
    pub fn whole(self, tag: &str) -> Option<u32> {
        u32::from_str_radix(self.text(tag)?, 16).ok()
    }

    pub fn flag(self, tag: &str) -> Option<bool> {
        self.text(tag).map(|v| v != "0")
    }
}

/// Inflates one `mkTS` chunk and reads it.
pub(crate) fn read(compressed: &[u8]) -> Option<Vec<Field>> {
    let mut bytes = Vec::new();
    flate2::read::ZlibDecoder::new(compressed)
        .take(MOST_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MOST_BYTES {
        return None;
    }
    parse(&bytes)
}

pub(crate) fn parse(bytes: &[u8]) -> Option<Vec<Field>> {
    let mut left = MOST_FIELDS;
    let (fields, rest) = fields(bytes, 0, &mut left)?;
    rest.is_empty().then_some(fields)
}

/// Fields up to the end of the input or a closing brace, and what follows them.
fn fields<'a>(mut at: &'a [u8], depth: usize, left: &mut usize) -> Option<(Vec<Field>, &'a [u8])> {
    let mut out = Vec::new();
    while at.first().is_some_and(|b| *b != b'}') {
        *left = left.checked_sub(1)?;
        let (head, rest) = at.split_first_chunk::<5>()?;
        let [a, b, c, kind, open] = *head;
        if open != b'{' {
            return None;
        }
        let (value, rest) = match kind {
            b'v' => {
                if depth >= DEEPEST {
                    return None;
                }
                let (inner, rest) = fields(rest, depth + 1, left)?;
                (Value::List(inner), rest)
            }
            b's' => {
                let (count, rest) = rest.split_first_chunk::<2>()?;
                let length = usize::from(u16::from_be_bytes(*count)) * 2;
                let (text, rest) = rest.split_at_checked(length)?;
                let units = text
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|u| u16::from_be_bytes(*u));
                let text = char::decode_utf16(units)
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                (Value::Text(text), rest)
            }
            _ => {
                let end = rest.iter().position(|b| *b == b'}')?;
                let (text, rest) = rest.split_at_checked(end)?;
                (
                    Value::Text(String::from_utf8_lossy(text).into_owned()),
                    rest,
                )
            }
        };
        at = rest.strip_prefix(b"}")?;
        out.push(Field {
            tag: [a, b, c],
            value,
        });
    }
    Some((out, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_fields_and_strings() {
        let fields = parse(b"MKBv{WIDf{200}BSPi{c8}INMs{\x00\x02\x00h\x00}}TILv{}}").unwrap();
        let top = List(&fields).list("MKB").unwrap();
        assert_eq!(top.number("WID"), Some(200.0));
        assert_eq!(top.whole("BSP"), Some(200));
        assert_eq!(top.text("INM"), Some("h}"));
        assert_eq!(top.list("TIL").unwrap().0.len(), 0);
    }

    #[test]
    fn refuses_damaged_trees() {
        for bad in [
            &b"MKBv{"[..],
            b"MKBv{WIDf{2}",
            b"INMs{\xff\xff}",
            b"WIDf{2}}",
            b"nonsense",
        ] {
            assert!(parse(bad).is_none(), "{bad:?}");
        }
        let deep = "ABCv{".repeat(10_000);
        assert!(parse(deep.as_bytes()).is_none());
    }
}
