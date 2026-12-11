//! OPC package access: the zip container, parts and relationships.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use crate::util::attr;

#[derive(Clone, Debug)]
pub struct Rel {
    pub kind: String,
    pub target: String,
    pub external: bool,
}

pub struct Package {
    files: HashMap<String, Vec<u8>>,
}

impl Package {
    pub fn open(bytes: &[u8]) -> Result<Package, String> {
        if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
            return Err(if bytes.windows(18).any(|w| w == "EncryptedPackage".encode_utf16().flat_map(|c| c.to_le_bytes()).take(18).collect::<Vec<u8>>().as_slice()) {
                "パスワードで保護（暗号化）された文書には対応していません。Wordでパスワードを解除して保存し直してください。".into()
            } else {
                "古いWord形式（.doc）の文書には対応していません。Wordで .docx 形式として保存し直してください。".into()
            });
        }
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a valid .docx (zip) file: {e}"))?;
        let mut files = HashMap::new();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
            if f.is_dir() { continue; }
            let name = f.name().map_err(|e| e.to_string())?.trim_start_matches('/').to_string();
            let mut buf = Vec::with_capacity(f.size() as usize);
            f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            files.insert(name, buf);
        }
        if let Some(m) = files.get("mimetype") {
            if m.starts_with(b"application/vnd.oasis.opendocument") {
                return Err("この文書はWord形式ではなく、OpenDocument形式（.odt）です。".into());
            }
        }
        Ok(Package { files })
    }

    pub fn bytes(&self, path: &str) -> Option<&[u8]> {
        let p = path.trim_start_matches('/');
        self.files.get(p).map(|v| v.as_slice()).or_else(|| {
            // Zip entries are case-sensitive but some producers are sloppy.
            self.files.iter().find(|(k, _)| k.eq_ignore_ascii_case(p)).map(|(_, v)| v.as_slice())
        })
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let b = self.bytes(path)?;
        let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
        if b.starts_with(&[0xFF, 0xFE]) {
            let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            return Some(String::from_utf16_lossy(&u));
        }
        Some(String::from_utf8_lossy(b).into_owned())
    }

    /// Location of the main document part, from `_rels/.rels`.
    pub fn main_part(&self) -> String {
        if let Some(rels) = self.rels_of("") {
            for r in rels.values() {
                if r.kind.ends_with("/officeDocument") {
                    return r.target.clone();
                }
            }
        }
        "word/document.xml".into()
    }

    /// Relationships of a part, keyed by id, with targets resolved to package paths.
    pub fn rels_of(&self, part: &str) -> Option<HashMap<String, Rel>> {
        let (dir, file) = match part.rfind('/') {
            Some(i) => (&part[..i], &part[i + 1..]),
            None => ("", part),
        };
        let rels_path = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let xml = self.text(&rels_path)?;
        let doc = roxmltree::Document::parse(&xml).ok()?;
        let mut out = HashMap::new();
        for n in doc.descendants().filter(|n| n.tag_name().name() == "Relationship") {
            let (Some(id), Some(target)) = (attr(n, "Id"), attr(n, "Target")) else { continue };
            let external = attr(n, "TargetMode") == Some("External");
            let target = if external { target.to_string() } else { resolve(dir, target) };
            out.insert(id.to_string(), Rel { kind: attr(n, "Type").unwrap_or("").to_string(), target, external });
        }
        Some(out)
    }
}

fn resolve(base_dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_string();
    }
    let mut parts: Vec<&str> = if base_dir.is_empty() { vec![] } else { base_dir.split('/').collect() };
    for seg in target.split('/') {
        match seg {
            "." | "" => {}
            ".." => { parts.pop(); }
            s => parts.push(s),
        }
    }
    parts.join("/")
}
