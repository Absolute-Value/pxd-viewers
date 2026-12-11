//! Theme fonts and colours (word/theme/theme1.xml).

use std::collections::HashMap;

use crate::util::*;

#[derive(Default, Debug, Clone)]
pub struct Theme {
    pub major_latin: Option<String>,
    pub major_ea: Option<String>,
    pub minor_latin: Option<String>,
    pub minor_ea: Option<String>,
    pub colors: HashMap<String, String>,
}

impl Theme {
    pub fn parse(xml: &str) -> Theme {
        let mut t = Theme::default();
        let Ok(doc) = roxmltree::Document::parse(xml) else { return t };
        let font_of = |n: roxmltree::Node, script_ea: bool| -> (Option<String>, Option<String>) {
            let latin = child(n, "latin").and_then(|x| attr(x, "typeface")).filter(|s| !s.is_empty()).map(String::from);
            let mut ea = child(n, "ea").and_then(|x| attr(x, "typeface")).filter(|s| !s.is_empty()).map(String::from);
            if ea.is_none() && script_ea {
                ea = children(n, "font")
                    .find(|f| attr(*f, "script") == Some("Jpan"))
                    .and_then(|f| attr(f, "typeface"))
                    .map(String::from);
            }
            (latin, ea)
        };
        if let Some(m) = descendant(doc.root(), "majorFont") {
            (t.major_latin, t.major_ea) = font_of(m, true);
        }
        if let Some(m) = descendant(doc.root(), "minorFont") {
            (t.minor_latin, t.minor_ea) = font_of(m, true);
        }
        if let Some(cs) = descendant(doc.root(), "clrScheme") {
            for c in cs.children().filter(|c| c.is_element()) {
                let val = child(c, "srgbClr").and_then(|x| attr(x, "val"))
                    .or_else(|| child(c, "sysClr").and_then(|x| attr(x, "lastClr")));
                if let Some(v) = val {
                    t.colors.insert(name(c).to_string(), format!("#{v}"));
                }
            }
        }
        t
    }

    pub fn font(&self, theme_attr: &str) -> Option<String> {
        let f = match theme_attr {
            "majorHAnsi" | "majorAscii" | "majorBidi" => &self.major_latin,
            "majorEastAsia" => &self.major_ea,
            "minorHAnsi" | "minorAscii" | "minorBidi" => &self.minor_latin,
            "minorEastAsia" => &self.minor_ea,
            _ => return None,
        };
        f.clone()
    }

    /// Resolve a DrawingML scheme colour name (tx1, bg1, accent1, ...).
    pub fn scheme_color(&self, name: &str) -> Option<String> {
        let key = match name {
            "tx1" | "dark1" => "dk1",
            "tx2" | "dark2" => "dk2",
            "bg1" | "light1" => "lt1",
            "bg2" | "light2" => "lt2",
            other => other,
        };
        self.colors.get(key).cloned()
    }
}
