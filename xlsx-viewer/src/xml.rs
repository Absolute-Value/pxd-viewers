//! Minimal, allocation-light pull XML parser sufficient for OOXML parts.
//! Namespace prefixes are stripped from element and attribute names.

use std::borrow::Cow;

pub enum Ev<'a> {
    Start(Tag<'a>),
    /// End tag. Also emitted right after `Start` for self-closing tags.
    End(&'a str),
    Text(Cow<'a, str>),
}

pub struct Tag<'a> {
    pub name: &'a str,
    raw_attrs: &'a str,
    pub self_closing: bool,
}

fn local(name: &str) -> &str {
    match name.rfind(':') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

impl<'a> Tag<'a> {
    pub fn attrs(&self) -> AttrIter<'a> {
        AttrIter { s: self.raw_attrs }
    }
    pub fn attr(&self, key: &str) -> Option<Cow<'a, str>> {
        self.attrs().find(|(k, _)| *k == key).map(|(_, v)| v)
    }
    pub fn attr_f64(&self, key: &str) -> Option<f64> {
        self.attr(key).and_then(|v| v.trim().parse().ok())
    }
    pub fn attr_u32(&self, key: &str) -> Option<u32> {
        self.attr(key).and_then(|v| v.trim().parse::<f64>().ok()).map(|v| v as u32)
    }
    pub fn attr_bool(&self, key: &str) -> Option<bool> {
        self.attr(key).map(|v| matches!(v.as_ref(), "1" | "true" | "on"))
    }
}

pub struct AttrIter<'a> {
    s: &'a str,
}

impl<'a> Iterator for AttrIter<'a> {
    type Item = (&'a str, Cow<'a, str>);
    fn next(&mut self) -> Option<Self::Item> {
        let s = self.s.trim_start();
        let eq = s.find('=')?;
        let key = s[..eq].trim();
        let rest = s[eq + 1..].trim_start();
        let q = rest.chars().next()?;
        if q != '"' && q != '\'' {
            self.s = "";
            return None;
        }
        let end = rest[1..].find(q)? + 1;
        let val = &rest[1..end];
        self.s = &rest[end + 1..];
        Some((local(key), unescape(val)))
    }
}

pub fn unescape(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(semi) = rest.find(';') {
            let ent = &rest[1..semi];
            let ch = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = ch {
                out.push(c);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

pub struct Reader<'a> {
    s: &'a str,
    pos: usize,
    pending_end: Option<&'a str>,
}

impl<'a> Reader<'a> {
    pub fn new(s: &'a str) -> Self {
        let s = s.strip_prefix('\u{feff}').unwrap_or(s);
        Reader { s, pos: 0, pending_end: None }
    }
}

impl<'a> Iterator for Reader<'a> {
    type Item = Ev<'a>;
    fn next(&mut self) -> Option<Ev<'a>> {
        if let Some(n) = self.pending_end.take() {
            return Some(Ev::End(n));
        }
        loop {
            let s = self.s;
            if self.pos >= s.len() {
                return None;
            }
            let rest = &s[self.pos..];
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.pos += end;
                return Some(Ev::Text(unescape(&rest[..end])));
            }
            if rest.starts_with("<!--") {
                self.pos += rest.find("-->").map(|i| i + 3).unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with("<![CDATA[") {
                let end = rest.find("]]>").unwrap_or(rest.len());
                self.pos += (end + 3).min(rest.len());
                return Some(Ev::Text(Cow::Borrowed(&rest[9..end])));
            }
            if rest.starts_with("<?") || rest.starts_with("<!") {
                self.pos += rest.find('>').map(|i| i + 1).unwrap_or(rest.len());
                continue;
            }
            // find end of tag, respecting quotes
            let bytes = rest.as_bytes();
            let mut i = 1;
            let mut quote = 0u8;
            while i < bytes.len() {
                let b = bytes[i];
                if quote != 0 {
                    if b == quote {
                        quote = 0;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = b;
                } else if b == b'>' {
                    break;
                }
                i += 1;
            }
            let inner = &rest[1..i.min(rest.len())];
            self.pos += (i + 1).min(rest.len());
            if let Some(n) = inner.strip_prefix('/') {
                return Some(Ev::End(local(n.trim())));
            }
            let (inner, self_closing) = match inner.strip_suffix('/') {
                Some(x) => (x, true),
                None => (inner, false),
            };
            let name_end = inner
                .find(|c: char| c.is_ascii_whitespace())
                .unwrap_or(inner.len());
            let name = local(&inner[..name_end]);
            if self_closing {
                self.pending_end = Some(name);
            }
            return Some(Ev::Start(Tag { name, raw_attrs: &inner[name_end..], self_closing }));
        }
    }
}

/// Decode the OOXML `_xHHHH_` escape used in strings.
pub fn decode_ooxml_escapes(s: &str) -> String {
    if !s.contains("_x") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < s.len() {
        if i + 7 <= s.len()
            && &b[i..i + 2] == b"_x"
            && b[i + 6] == b'_'
            && b[i + 2..i + 6].iter().all(|c| c.is_ascii_hexdigit())
        {
            if let Ok(v) = u32::from_str_radix(&s[i + 2..i + 6], 16) {
                if let Some(c) = char::from_u32(v) {
                    if c != '\r' {
                        out.push(c);
                    }
                    i += 7;
                    continue;
                }
            }
        }
        let c = s[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Small DOM for deeply nested parts such as charts and drawings.
#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    pub text: String,
}

impl Node {
    pub fn parse(s: &str) -> Node {
        let mut stack = vec![Node { name: "#doc".into(), ..Default::default() }];
        for ev in Reader::new(s) {
            match ev {
                Ev::Start(t) => {
                    let n = Node {
                        name: t.name.to_string(),
                        attrs: t.attrs().map(|(k, v)| (k.to_string(), v.into_owned())).collect(),
                        ..Default::default()
                    };
                    stack.push(n);
                }
                Ev::End(_) => {
                    if stack.len() > 1 {
                        let n = stack.pop().unwrap();
                        stack.last_mut().unwrap().children.push(n);
                    }
                }
                Ev::Text(t) => {
                    if let Some(n) = stack.last_mut() {
                        n.text.push_str(&t);
                    }
                }
            }
        }
        while stack.len() > 1 {
            let n = stack.pop().unwrap();
            stack.last_mut().unwrap().children.push(n);
        }
        stack.pop().unwrap()
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    pub fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
    /// Path of child names separated by '/'.
    pub fn get(&self, path: &str) -> Option<&Node> {
        let mut n = self;
        for p in path.split('/') {
            n = n.child(p)?;
        }
        Some(n)
    }
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    pub fn val(&self) -> Option<&str> {
        self.attr("val")
    }
    /// `<x val="..."/>` child value
    pub fn cval(&self, child: &str) -> Option<&str> {
        self.child(child).and_then(|c| c.val())
    }
    pub fn cval_f(&self, child: &str) -> Option<f64> {
        self.cval(child).and_then(|v| v.trim().parse().ok())
    }
    /// Boolean child: present without val means true.
    pub fn cbool(&self, child: &str) -> Option<bool> {
        self.child(child).map(|c| !matches!(c.val(), Some("0") | Some("false")))
    }
    /// Depth-first search.
    pub fn find(&self, name: &str) -> Option<&Node> {
        for c in &self.children {
            if c.name == name {
                return Some(c);
            }
            if let Some(f) = c.find(name) {
                return Some(f);
            }
        }
        None
    }
    pub fn find_all<'a>(&'a self, name: &str, out: &mut Vec<&'a Node>) {
        for c in &self.children {
            if c.name == name {
                out.push(c);
            }
            c.find_all(name, out);
        }
    }
}
