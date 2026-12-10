//! OPC (zip) package access and relationship resolution.

use std::collections::HashMap;
use std::io::Read;

pub struct Package {
    files: HashMap<String, Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct Rel {
    pub target: String,
    pub rtype: String,
    pub external: bool,
}

impl Package {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_bytes(data)
    }

    pub fn from_bytes(data: Vec<u8>) -> Result<Self, String> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))
            .map_err(|e| format!("not a pptx (zip) file: {e}"))?;
        let mut files = HashMap::new();
        for i in 0..zip.len() {
            let mut f = match zip.by_index(i) {
                Ok(f) => f,
                Err(_) => continue,
            };
            if f.is_dir() {
                continue;
            }
            let Ok(name) = f.name().map(|n| n.trim_start_matches('/').to_string()) else { continue };
            let mut buf = Vec::with_capacity(f.size() as usize);
            if f.read_to_end(&mut buf).is_ok() {
                files.insert(name, buf);
            }
        }
        Ok(Package { files })
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        let p = path.trim_start_matches('/');
        self.files.get(p).map(|v| v.as_slice()).or_else(|| {
            // case-insensitive fallback
            self.files
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(p))
                .map(|(_, v)| v.as_slice())
        })
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let b = self.get(path)?;
        let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
        Some(String::from_utf8_lossy(b).into_owned())
    }

    /// Relationships of a part, keyed by rId, targets resolved to absolute part names.
    pub fn rels(&self, part: &str) -> HashMap<String, Rel> {
        let mut out = HashMap::new();
        let (dir, file) = match part.rfind('/') {
            Some(i) => (&part[..i], &part[i + 1..]),
            None => ("", part),
        };
        let rels_path = if dir.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{dir}/_rels/{file}.rels")
        };
        let Some(xml) = self.text(&rels_path) else { return out };
        let Ok(doc) = roxmltree::Document::parse(&xml) else { return out };
        for n in doc.root_element().children().filter(|n| n.has_tag_name("Relationship")) {
            let id = n.attribute("Id").unwrap_or("").to_string();
            let target = n.attribute("Target").unwrap_or("");
            let external = n.attribute("TargetMode") == Some("External");
            let rtype = n.attribute("Type").unwrap_or("");
            let rtype = rtype.rsplit('/').next().unwrap_or("").to_string();
            let target = if external { target.to_string() } else { resolve(dir, target) };
            out.insert(id, Rel { target, rtype, external });
        }
        out
    }
}

/// Resolve a relative target against a directory, normalising `..` segments.
pub fn resolve(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        dir.split('/').filter(|s| !s.is_empty()).collect()
    };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}
