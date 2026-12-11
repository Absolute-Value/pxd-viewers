//! styles.xml, numbering.xml and settings.xml.

use std::collections::HashMap;

use roxmltree::Node;

use crate::props::*;
use crate::theme::Theme;
use crate::util::*;

#[derive(Clone, Debug, Default)]
pub struct CondFmt {
    pub ppr: PPr,
    pub rpr: RPr,
    pub tcpr: TcPr,
}

#[derive(Clone, Debug, Default)]
pub struct Style {
    pub kind: String,
    pub based_on: Option<String>,
    pub link_num: Option<String>,
    pub ppr: PPr,
    pub rpr: RPr,
    pub tblpr: TblPr,
    pub tcpr: TcPr,
    pub cond: Vec<(String, CondFmt)>,
}

#[derive(Default)]
pub struct Styles {
    pub map: HashMap<String, Style>,
    pub default_para: Option<String>,
    pub default_char: Option<String>,
    pub default_table: Option<String>,
    pub doc_rpr: RPr,
    pub doc_ppr: PPr,
}

impl Styles {
    pub fn parse(xml: &str, theme: &Theme) -> Styles {
        let mut s = Styles::default();
        let Ok(doc) = roxmltree::Document::parse(xml) else { return s };
        if let Some(dd) = descendant(doc.root(), "docDefaults") {
            if let Some(r) = descendant(dd, "rPr") { s.doc_rpr = RPr::parse(r, theme); }
            if let Some(p) = descendant(dd, "pPr") { s.doc_ppr = PPr::parse(p); }
        }
        for st in doc.descendants().filter(|n| n.tag_name().name() == "style") {
            let Some(id) = attr(st, "styleId") else { continue };
            let kind = attr(st, "type").unwrap_or("paragraph").to_string();
            let mut style = Style { kind: kind.clone(), ..Default::default() };
            style.based_on = child(st, "basedOn").and_then(|b| attr(b, "val")).map(String::from);
            if let Some(p) = child(st, "pPr") { style.ppr = PPr::parse(p); }
            if let Some(r) = child(st, "rPr") { style.rpr = RPr::parse(r, theme); }
            if let Some(t) = child(st, "tblPr") { style.tblpr = TblPr::parse(t); }
            if let Some(t) = child(st, "tcPr") { style.tcpr = TcPr::parse(t); }
            for c in children(st, "tblStylePr") {
                let mut f = CondFmt::default();
                if let Some(p) = child(c, "pPr") { f.ppr = PPr::parse(p); }
                if let Some(r) = child(c, "rPr") { f.rpr = RPr::parse(r, theme); }
                if let Some(t) = child(c, "tcPr") { f.tcpr = TcPr::parse(t); }
                // Conditional tblPr borders apply to the cells of that region.
                if let Some(t) = child(c, "tblPr") {
                    let tp = TblPr::parse(t);
                    let mut b = tp.borders.clone();
                    b.merge(&f.tcpr.borders);
                    f.tcpr.borders = b;
                }
                style.cond.push((attr(c, "type").unwrap_or("").to_string(), f));
            }
            if kind == "numbering" {
                style.link_num = style.ppr.num_id.clone();
            }
            if attr(st, "default").is_some_and(|v| v == "1" || v == "true") {
                match kind.as_str() {
                    "paragraph" => s.default_para = Some(id.into()),
                    "character" => s.default_char = Some(id.into()),
                    "table" => s.default_table = Some(id.into()),
                    _ => {}
                }
            }
            s.map.insert(id.to_string(), style);
        }
        s
    }

    /// Style ids from the root ancestor down to `id`.
    pub fn chain(&self, id: &str) -> Vec<&Style> {
        let mut out = vec![];
        let mut cur = Some(id.to_string());
        let mut guard = 0;
        while let Some(c) = cur {
            guard += 1;
            if guard > 32 { break; }
            match self.map.get(&c) {
                Some(s) => { out.push(s); cur = s.based_on.clone(); }
                None => break,
            }
        }
        out.reverse();
        out
    }

    pub fn para_props(&self, id: Option<&str>) -> (PPr, RPr) {
        let mut p = PPr::default();
        let mut r = RPr::default();
        let id = id.map(String::from).or_else(|| self.default_para.clone());
        if let Some(id) = id {
            for s in self.chain(&id) {
                p.merge(&s.ppr);
                r.merge(&s.rpr);
            }
        }
        p.style = None;
        (p, r)
    }

    pub fn char_props(&self, id: &str) -> RPr {
        let mut r = RPr::default();
        for s in self.chain(id) { r.merge(&s.rpr); }
        r.style = None;
        r
    }

    pub fn table_style(&self, id: Option<&str>) -> (TblPr, PPr, RPr, TcPr, Vec<(String, CondFmt)>) {
        let mut t = TblPr::default();
        let mut p = PPr::default();
        let mut r = RPr::default();
        let mut tc = TcPr::default();
        let mut cond: Vec<(String, CondFmt)> = vec![];
        let id = id.map(String::from).or_else(|| self.default_table.clone());
        if let Some(id) = id {
            for s in self.chain(&id) {
                t.merge(&s.tblpr);
                p.merge(&s.ppr);
                r.merge(&s.rpr);
                tc.merge(&s.tcpr);
                for (k, f) in &s.cond {
                    if let Some(e) = cond.iter_mut().find(|(ek, _)| ek == k) {
                        e.1.ppr.merge(&f.ppr);
                        e.1.rpr.merge(&f.rpr);
                        e.1.tcpr.merge(&f.tcpr);
                    } else {
                        cond.push((k.clone(), f.clone()));
                    }
                }
            }
        }
        (t, p, r, tc, cond)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Level {
    pub start: i64,
    pub fmt: String,
    pub text: String,
    pub jc: String,
    pub suff: String,
    pub ppr: PPr,
    pub rpr: RPr,
    pub restart: Option<u32>,
    pub is_lgl: bool,
    pub pic: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Num {
    pub abs: String,
    pub overrides: HashMap<u32, (Option<i64>, Option<Level>)>,
}

#[derive(Default)]
pub struct Numbering {
    pub abstracts: HashMap<String, Vec<Level>>,
    pub abs_style_link: HashMap<String, String>,
    pub nums: HashMap<String, Num>,
    pub pic_bullets: HashMap<String, String>,
}

fn parse_level(l: Node, theme: &Theme) -> Level {
    let v = |n: &str| child(l, n).and_then(|c| attr(c, "val"));
    Level {
        start: v("start").and_then(|s| s.parse().ok()).unwrap_or(0),
        fmt: v("numFmt").unwrap_or("decimal").to_string(),
        text: v("lvlText").unwrap_or("").to_string(),
        jc: v("lvlJc").unwrap_or("left").to_string(),
        suff: v("suff").unwrap_or("tab").to_string(),
        ppr: child(l, "pPr").map(PPr::parse).unwrap_or_default(),
        rpr: child(l, "rPr").map(|r| RPr::parse(r, theme)).unwrap_or_default(),
        restart: v("lvlRestart").and_then(|s| s.parse().ok()),
        is_lgl: child(l, "isLgl").is_some_and(on_off),
        pic: v("lvlPicBulletId").map(String::from),
    }
}

impl Numbering {
    pub fn parse(xml: &str, theme: &Theme) -> Numbering {
        let mut n = Numbering::default();
        let Ok(doc) = roxmltree::Document::parse(xml) else { return n };
        let root = doc.root_element();
        for a in children(root, "abstractNum") {
            let Some(id) = attr(a, "abstractNumId") else { continue };
            let mut lv = vec![Level::default(); 9];
            for l in children(a, "lvl") {
                let i: usize = attr(l, "ilvl").and_then(|s| s.parse().ok()).unwrap_or(0);
                if i < 9 { lv[i] = parse_level(l, theme); }
            }
            if let Some(link) = child(a, "numStyleLink").and_then(|c| attr(c, "val")) {
                n.abs_style_link.insert(id.to_string(), link.to_string());
            }
            n.abstracts.insert(id.to_string(), lv);
        }
        for m in children(root, "num") {
            let Some(id) = attr(m, "numId") else { continue };
            let abs = child(m, "abstractNumId").and_then(|c| attr(c, "val")).unwrap_or("").to_string();
            let mut overrides = HashMap::new();
            for o in children(m, "lvlOverride") {
                let i: u32 = attr(o, "ilvl").and_then(|s| s.parse().ok()).unwrap_or(0);
                let start = child(o, "startOverride").and_then(|c| attr(c, "val")).and_then(|s| s.parse().ok());
                let lvl = child(o, "lvl").map(|l| parse_level(l, theme));
                overrides.insert(i, (start, lvl));
            }
            n.nums.insert(id.to_string(), Num { abs, overrides });
        }
        for pb in children(root, "numPicBullet") {
            if let (Some(id), Some(img)) = (attr(pb, "numPicBulletId"), descendant(pb, "imagedata").or_else(|| descendant(pb, "blip"))) {
                if let Some(r) = attr(img, "id").or(attr(img, "embed")) {
                    n.pic_bullets.insert(id.to_string(), r.to_string());
                }
            }
        }
        n
    }

    /// Resolve numId -> (abstract id, levels with overrides applied).
    pub fn levels(&self, num_id: &str, styles: &Styles) -> Option<(String, Vec<Level>)> {
        let num = self.nums.get(num_id)?;
        let mut abs = num.abs.clone();
        // numStyleLink: the abstract defers to a numbering style that points at another num.
        if let Some(st) = self.abs_style_link.get(&abs) {
            if let Some(other) = styles.map.get(st).and_then(|s| s.link_num.clone()) {
                if let Some(o) = self.nums.get(&other) { abs = o.abs.clone(); }
            }
        }
        let mut lv = self.abstracts.get(&abs)?.clone();
        for (i, (_, l)) in &num.overrides {
            if let (Some(l), Some(slot)) = (l, lv.get_mut(*i as usize)) { *slot = l.clone(); }
        }
        Some((abs, lv))
    }
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub default_tab: f32,
    pub compat_mode: u32,
    pub even_odd_headers: bool,
    pub auto_hyphen: bool,
    pub no_html_autospacing: bool,
}

impl Settings {
    pub fn parse(xml: Option<&str>) -> Settings {
        let mut s = Settings { default_tab: 36.0, compat_mode: 12, even_odd_headers: false, auto_hyphen: false, no_html_autospacing: false };
        let Some(xml) = xml else { return s };
        let Ok(doc) = roxmltree::Document::parse(xml) else { return s };
        for n in doc.descendants().filter(|n| n.is_element()) {
            match name(n) {
                "defaultTabStop" => if let Some(v) = attr(n, "val").and_then(tw) { if v > 0.0 { s.default_tab = v; } },
                "evenAndOddHeaders" => s.even_odd_headers = on_off(n),
                "autoHyphenation" => s.auto_hyphen = on_off(n),
                "doNotUseHTMLParagraphAutoSpacing" => s.no_html_autospacing = on_off(n),
                "compatSetting" if attr(n, "name") == Some("compatibilityMode") => {
                    if let Some(v) = attr(n, "val").and_then(|v| v.parse().ok()) { s.compat_mode = v; }
                }
                _ => {}
            }
        }
        s
    }
}
