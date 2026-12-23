//! The objects of a PDF file. Objects are found by looking for them rather than through the
//! cross-reference table, so that slightly broken files still open. Sizes and depths are
//! limited, and nothing here panics on any input.

use std::collections::BTreeMap;
use std::io::Read as _;

/// Most bytes one stream may unpack to.
const MOST_STREAM: u64 = 128 << 20;
const MOST_OBJECTS: usize = 200_000;
const DEEPEST: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Obj {
    Null,
    Bool(bool),
    Num(f64),
    Name(String),
    Text(Vec<u8>),
    Array(Vec<Obj>),
    Dict(Dict),
    Stream(Dict, Vec<u8>),
    Ref(u32),
    /// A bare word, such as an operator of a content stream.
    Word(Vec<u8>),
}

pub(crate) type Dict = BTreeMap<String, Obj>;

fn space(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn delimiter(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

pub(crate) struct Lexer<'a> {
    pub data: &'a [u8],
    pub at: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Lexer { data, at: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }

    pub fn skip_space(&mut self) {
        while let Some(b) = self.peek() {
            if space(b) {
                self.at += 1;
            } else if b == b'%' {
                while self.peek().is_some_and(|b| b != b'\n' && b != b'\r') {
                    self.at += 1;
                }
            } else {
                break;
            }
        }
    }

    fn word(&mut self) -> &'a [u8] {
        let start = self.at;
        while self.peek().is_some_and(|b| !space(b) && !delimiter(b)) {
            self.at += 1;
        }
        &self.data[start..self.at]
    }

    fn literal(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut depth = 1;
        while let Some(b) = self.peek() {
            self.at += 1;
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'\\' => {
                    let Some(next) = self.peek() else { break };
                    self.at += 1;
                    match next {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' | b'f' => {}
                        b'0'..=b'7' => {
                            let mut v = u32::from(next - b'0');
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        v = v * 8 + u32::from(d - b'0');
                                        self.at += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        b'\r' | b'\n' => {}
                        other => out.push(other),
                    }
                    continue;
                }
                _ => {}
            }
            out.push(b);
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        let mut digits = Vec::new();
        while let Some(b) = self.peek() {
            self.at += 1;
            if b == b'>' {
                break;
            }
            if let Some(d) = char::from(b).to_digit(16) {
                digits.push(d as u8);
            }
        }
        digits
            .chunks(2)
            .map(|p| p[0] * 16 + p.get(1).copied().unwrap_or(0))
            .collect()
    }

    fn name(&mut self) -> String {
        let raw = self.word();
        let mut out = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            let escaped = (raw[i] == b'#')
                .then(|| raw.get(i + 1..i + 3))
                .flatten()
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(b) = escaped {
                out.push(b);
                i += 3;
            } else {
                out.push(raw[i]);
                i += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// The next value or bare word. `None` at the end.
    pub fn next(&mut self) -> Option<Obj> {
        self.value(0)
    }

    fn value(&mut self, depth: usize) -> Option<Obj> {
        self.skip_space();
        let b = self.peek()?;
        if depth > DEEPEST {
            self.at = self.data.len();
            return None;
        }
        self.at += 1;
        Some(match b {
            b'/' => Obj::Name(self.name()),
            b'(' => Obj::Text(self.literal()),
            b'<' if self.peek() == Some(b'<') => {
                self.at += 1;
                let mut dict = Dict::new();
                loop {
                    self.skip_space();
                    if self.data[self.at..].starts_with(b">>") {
                        self.at += 2;
                        break;
                    }
                    let Some(key) = self.value(depth + 1) else {
                        break;
                    };
                    let Obj::Name(key) = key else { continue };
                    let Some(value) = self.value(depth + 1) else {
                        break;
                    };
                    dict.insert(key, value);
                }
                Obj::Dict(dict)
            }
            b'<' => Obj::Text(self.hex()),
            b'[' => {
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    if self.peek() == Some(b']') {
                        self.at += 1;
                        break;
                    }
                    if items.len() > 100_000 {
                        break;
                    }
                    let Some(item) = self.value(depth + 1) else {
                        break;
                    };
                    items.push(item);
                }
                Obj::Array(items)
            }
            b']' | b')' | b'>' | b'{' | b'}' => Obj::Word(vec![b]),
            _ => {
                self.at -= 1;
                let word = self.word();
                let text = std::str::from_utf8(word).unwrap_or("");
                match word {
                    b"true" => Obj::Bool(true),
                    b"false" => Obj::Bool(false),
                    b"null" => Obj::Null,
                    _ => match text.parse::<f64>() {
                        Ok(v) if v.is_finite() => {
                            let v = v.clamp(-1e12, 1e12);
                            self.reference(v).unwrap_or(Obj::Num(v))
                        }
                        _ => Obj::Word(word.to_vec()),
                    },
                }
            }
        })
    }

    /// `12 0 R`, having just read the 12.
    fn reference(&mut self, first: f64) -> Option<Obj> {
        if first < 0.0 || first.fract() != 0.0 {
            return None;
        }
        let back = self.at;
        self.skip_space();
        let generation = self.word();
        if !generation.is_empty() && generation.iter().all(u8::is_ascii_digit) {
            self.skip_space();
            if self.word() == b"R" {
                return Some(Obj::Ref(first as u32));
            }
        }
        self.at = back;
        None
    }
}

fn find(data: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    data.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

/// Undoes the PNG and TIFF predictors.
fn unpredict(data: Vec<u8>, parms: &Dict) -> Vec<u8> {
    let number = |k: &str, or: f64| match parms.get(k) {
        Some(Obj::Num(v)) => *v,
        _ => or,
    };
    let predictor = number("Predictor", 1.0) as u32;
    if predictor < 2 {
        return data;
    }
    let colors = number("Colors", 1.0).clamp(1.0, 32.0) as usize;
    let bits = number("BitsPerComponent", 8.0).clamp(1.0, 16.0) as usize;
    let columns = number("Columns", 1.0).clamp(1.0, 100_000.0) as usize;
    let pixel = (colors * bits).div_ceil(8);
    let row = (colors * bits * columns).div_ceil(8);
    if predictor == 2 {
        let mut out = data;
        for line in out.chunks_mut(row) {
            for i in pixel..line.len() {
                line[i] = line[i].wrapping_add(line[i - pixel]);
            }
        }
        return out;
    }
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    let mut above = vec![0u8; row];
    for line in data.chunks(row + 1) {
        let Some((&kind, rest)) = line.split_first() else {
            break;
        };
        let mut current = rest.to_vec();
        current.resize(row, 0);
        for i in 0..row {
            let a = if i >= pixel { current[i - pixel] } else { 0 };
            let b = above[i];
            let c = if i >= pixel { above[i - pixel] } else { 0 };
            let add = match kind {
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) = (
                        (p - i16::from(a)).abs(),
                        (p - i16::from(b)).abs(),
                        (p - i16::from(c)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => 0,
            };
            current[i] = current[i].wrapping_add(add);
        }
        out.extend_from_slice(&current);
        above = current;
    }
    out
}

fn ascii85(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut group = [0u8; 5];
    let mut n = 0;
    let flush = |group: &[u8; 5], n: usize, out: &mut Vec<u8>| {
        let value = group.iter().enumerate().fold(0u32, |v, (i, &d)| {
            let d = if i < n { d } else { 84 };
            v.wrapping_mul(85).wrapping_add(u32::from(d))
        });
        out.extend(&value.to_be_bytes()[..n.saturating_sub(1)]);
    };
    for &b in data {
        match b {
            b'~' => break,
            b'z' if n == 0 => out.extend([0; 4]),
            b'!'..=b'u' => {
                group[n] = b - b'!';
                n += 1;
                if n == 5 {
                    flush(&group, 5, &mut out);
                    n = 0;
                }
            }
            _ => {}
        }
    }
    if n > 0 {
        flush(&group, n, &mut out);
    }
    out
}

/// The objects of a file by number.
pub(crate) struct File {
    pub objects: BTreeMap<u32, Obj>,
    pub encrypted: bool,
    /// Bytes unpacked so far; there is a limit over the whole file.
    budget: std::cell::Cell<u64>,
}

impl File {
    pub fn read(data: &[u8]) -> File {
        let mut file = File {
            objects: BTreeMap::new(),
            encrypted: false,
            budget: std::cell::Cell::new(512 << 20),
        };
        let mut from = 0;
        while let Some(at) = find(data, from, b"obj") {
            from = at + 3;
            // "12 0 obj": two numbers before the word.
            let mut i = at;
            let mut number = None;
            for round in 0..2 {
                while i > 0 && space(data[i - 1]) {
                    i -= 1;
                }
                let end = i;
                while i > 0 && data[i - 1].is_ascii_digit() {
                    i -= 1;
                }
                if i == end {
                    number = None;
                    break;
                }
                if round == 1 {
                    number = std::str::from_utf8(&data[i..end])
                        .ok()
                        .and_then(|s| s.parse::<u32>().ok());
                }
            }
            let Some(number) = number else { continue };
            let mut lexer = Lexer { data, at: at + 3 };
            let Some(mut value) = lexer.next() else {
                continue;
            };
            lexer.skip_space();
            if let Obj::Dict(dict) = &value
                && data[lexer.at..].starts_with(b"stream")
            {
                let mut start = lexer.at + 6;
                if data.get(start) == Some(&b'\r') {
                    start += 1;
                }
                if data.get(start) == Some(&b'\n') {
                    start += 1;
                }
                let stated = match dict.get("Length") {
                    Some(Obj::Num(n)) => Some(*n as usize),
                    _ => None,
                };
                let end = stated
                    .and_then(|n| start.checked_add(n))
                    .filter(|&e| {
                        data.get(e..(e + 20).min(data.len()))
                            .is_some_and(|t| t.windows(9).any(|w| w == b"endstream"))
                    })
                    .or_else(|| find(data, start, b"endstream"));
                let Some(end) = end else { continue };
                let body = data.get(start..end).unwrap_or(&[]).to_vec();
                value = Obj::Stream(dict.clone(), body);
                from = end;
            } else {
                from = lexer.at;
            }
            if file.objects.len() < MOST_OBJECTS {
                file.objects.insert(number, value);
            }
        }
        file.encrypted = find(data, 0, b"/Encrypt").is_some();
        file.unpack_object_streams();
        file
    }

    fn unpack_object_streams(&mut self) {
        let holders: Vec<u32> = self
            .objects
            .iter()
            .filter(|(_, o)| {
                matches!(o, Obj::Stream(d, _) if d.get("Type") == Some(&Obj::Name("ObjStm".into())))
            })
            .map(|(&n, _)| n)
            .collect();
        for holder in holders {
            let Some(Obj::Stream(dict, body)) = self.objects.get(&holder) else {
                continue;
            };
            let Some(data) = self.decode(dict, body) else {
                continue;
            };
            let count = self
                .number(dict.get("N"))
                .unwrap_or(0.0)
                .clamp(0.0, 100_000.0) as usize;
            let first = self.number(dict.get("First")).unwrap_or(0.0).max(0.0) as usize;
            let mut head = Lexer::new(&data);
            let mut entries = Vec::new();
            for _ in 0..count {
                let (Some(Obj::Num(number)), Some(Obj::Num(offset))) = (head.next(), head.next())
                else {
                    break;
                };
                entries.push((number as u32, offset.max(0.0) as usize));
            }
            for (number, offset) in entries {
                let at = first.saturating_add(offset);
                if at >= data.len() || self.objects.len() >= MOST_OBJECTS {
                    continue;
                }
                if let Some(value) = (Lexer { data: &data, at }).next() {
                    self.objects.entry(number).or_insert(value);
                }
            }
        }
    }

    /// The value a reference leads to.
    pub fn resolve<'a>(&'a self, obj: &'a Obj) -> &'a Obj {
        let mut obj = obj;
        for _ in 0..8 {
            match obj {
                Obj::Ref(n) => obj = self.objects.get(n).unwrap_or(&Obj::Null),
                _ => return obj,
            }
        }
        &Obj::Null
    }

    pub fn number(&self, obj: Option<&Obj>) -> Option<f64> {
        match self.resolve(obj?) {
            Obj::Num(v) => Some(*v),
            _ => None,
        }
    }

    pub fn dict<'a>(&'a self, obj: Option<&'a Obj>) -> Option<&'a Dict> {
        match self.resolve(obj?) {
            Obj::Dict(d) | Obj::Stream(d, _) => Some(d),
            _ => None,
        }
    }

    pub fn array<'a>(&'a self, obj: Option<&'a Obj>) -> Option<&'a [Obj]> {
        match self.resolve(obj?) {
            Obj::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn name<'a>(&'a self, obj: Option<&'a Obj>) -> Option<&'a str> {
        match self.resolve(obj?) {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }

    pub fn numbers(&self, obj: Option<&Obj>) -> Vec<f64> {
        self.array(obj)
            .map(|a| a.iter().filter_map(|v| self.number(Some(v))).collect())
            .unwrap_or_default()
    }

    /// A stream's bytes with its filters undone. Picture formats are left as they are.
    pub fn decode(&self, dict: &Dict, body: &[u8]) -> Option<Vec<u8>> {
        let filters: Vec<String> = match self.resolve(dict.get("Filter").unwrap_or(&Obj::Null)) {
            Obj::Name(n) => vec![n.clone()],
            Obj::Array(a) => a
                .iter()
                .filter_map(|f| self.name(Some(f)).map(String::from))
                .collect(),
            _ => Vec::new(),
        };
        let parms: Vec<Option<&Dict>> =
            match self.resolve(dict.get("DecodeParms").unwrap_or(&Obj::Null)) {
                Obj::Array(a) => a.iter().map(|p| self.dict(Some(p))).collect(),
                other => vec![self.dict(Some(other))],
            };
        let mut data = body.to_vec();
        for (i, filter) in filters.iter().take(4).enumerate() {
            data = match filter.as_str() {
                "FlateDecode" | "Fl" => {
                    let mut out = Vec::new();
                    let limit = MOST_STREAM.min(self.budget.get());
                    // A damaged tail still leaves what came before it.
                    let _ = flate2::read::ZlibDecoder::new(data.as_slice())
                        .take(limit)
                        .read_to_end(&mut out);
                    self.budget
                        .set(self.budget.get().saturating_sub(out.len() as u64));
                    match parms.get(i).copied().flatten() {
                        Some(p) => unpredict(out, p),
                        None => out,
                    }
                }
                "ASCII85Decode" | "A85" => ascii85(&data),
                "ASCIIHexDecode" | "AHx" => Lexer::new(&data).hex(),
                "DCTDecode" | "DCT" => data,
                _ => return None,
            };
        }
        Some(data)
    }
}
