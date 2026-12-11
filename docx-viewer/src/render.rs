//! Converts the WordprocessingML document into an HTML "galley" (a flow of blocks
//! grouped by section). Pagination happens afterwards in the viewer script, which
//! measures the real layout and distributes the blocks over pages like Word does.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use base64::Engine;
use roxmltree::Node;

use crate::package::{Package, Rel};
use crate::props::*;
use crate::styles::*;
use crate::theme::Theme;
use crate::util::*;

#[derive(Clone, Debug, Default)]
struct Grid {
    kind: String,
    pitch: f32,
    char_space: f32,
}

#[derive(Default)]
struct Field {
    instr: String,
    in_result: bool,
    replaced: bool,
}

/// Collects the inline content of one paragraph. A page break splits the
/// paragraph into several pieces, mirroring how Word continues it on the next page.
#[derive(Default)]
struct ParaBuf {
    pieces: Vec<(String, bool)>, // (html, ended by: true=page break, false=column break)
    cur: String,
    prefix: String,
    has_text: bool,
    max_natural: f32,
}

impl ParaBuf {
    fn brk(&mut self, page: bool) {
        let html = std::mem::take(&mut self.cur);
        self.pieces.push((html, page));
        self.has_text = false;
    }
}

pub struct Renderer<'p> {
    pkg: &'p Package,
    theme: Theme,
    styles: Styles,
    numbering: Numbering,
    settings: Settings,
    rels: HashMap<String, Rel>,
    counters: HashMap<String, [Option<i64>; 9]>,
    nums_seen: HashSet<String>,
    fields: Vec<Field>,
    grid: Grid,
    /// Current section: page width, left / right margin (pt).
    page_geom: (f32, f32, f32),
    tbl_ctx: Vec<(PPr, RPr)>,
    footnotes: HashMap<String, String>,
    endnotes: HashMap<String, String>,
    fn_refs: Vec<(String, usize)>,
    en_refs: Vec<(String, usize)>,
    hf_parts: HashMap<String, usize>,
    hf_html: Vec<String>,
    image_cache: HashMap<String, String>,
    in_note: bool,
    has_cjk: bool,
}

const NOTE_NUM: &str = "<span class=\"notenum\"></span>";

impl<'p> Renderer<'p> {
    pub fn new(pkg: &'p Package) -> Renderer<'p> {
        let main = pkg.main_part();
        let rels = pkg.rels_of(&main).unwrap_or_default();
        let find = |suffix: &str| rels.values().find(|r| r.kind.ends_with(suffix)).map(|r| r.target.clone());
        let theme = find("/theme").and_then(|p| pkg.text(&p)).map(|x| Theme::parse(&x)).unwrap_or_default();
        let styles = find("/styles").and_then(|p| pkg.text(&p)).map(|x| Styles::parse(&x, &theme)).unwrap_or_default();
        let numbering = find("/numbering").and_then(|p| pkg.text(&p)).map(|x| Numbering::parse(&x, &theme)).unwrap_or_default();
        let settings = Settings::parse(find("/settings").and_then(|p| pkg.text(&p)).as_deref());
        Renderer {
            pkg, theme, styles, numbering, settings, rels,
            counters: HashMap::new(), nums_seen: HashSet::new(), fields: vec![], grid: Grid::default(), page_geom: (595.3, 72.0, 72.0),
            tbl_ctx: vec![], footnotes: HashMap::new(), endnotes: HashMap::new(), fn_refs: vec![], en_refs: vec![],
            hf_parts: HashMap::new(), hf_html: vec![], image_cache: HashMap::new(), in_note: false, has_cjk: false,
        }
    }

    /// Render the whole document; returns the HTML fragment for #src plus metadata.
    pub fn render(&mut self) -> Result<String, String> {
        let main = self.pkg.main_part();
        let xml = self.pkg.text(&main).ok_or("word/document.xml not found")?;
        let doc = roxmltree::Document::parse_with_options(&xml, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() })
            .map_err(|e| format!("document.xml: {e}"))?;
        let body = descendant(doc.root(), "body").ok_or("document has no body")?;
        let main_rels = self.rels.clone();

        self.prerender_notes("/footnotes", true);
        self.prerender_notes("/endnotes", false);
        self.rels = main_rels.clone();

        let bg = descendant(doc.root(), "background").and_then(|b| attr(b, "color")).and_then(color);

        let mut blocks = vec![];
        flatten_blocks(body, &mut blocks);
        // Split into sections: a paragraph carrying sectPr closes a section.
        let mut groups: Vec<(Vec<Node>, Option<Node>)> = vec![];
        let mut cur = vec![];
        for b in blocks {
            let sp = if name(b) == "p" { child(b, "pPr").and_then(|p| child(p, "sectPr")) } else { None };
            cur.push(b);
            if let Some(sp) = sp {
                groups.push((std::mem::take(&mut cur), Some(sp)));
            }
        }
        groups.push((cur, child(body, "sectPr")));

        let mut out = String::new();
        let mut prev_refs: HashMap<String, usize> = HashMap::new();
        let ngroups = groups.len();
        for (gi, (nodes, sect)) in groups.into_iter().enumerate() {
            self.rels = main_rels.clone();
            let cfg = self.section_cfg(sect, &mut prev_refs);
            self.rels = main_rels.clone();
            let mut inner = self.render_blocks(&nodes);
            if gi == ngroups - 1 && !self.en_refs.is_empty() {
                inner.push_str("<div class=\"endnotes\">");
                for (id, n) in self.en_refs.clone() {
                    if let Some(h) = self.endnotes.get(&id) {
                        inner.push_str(&h.replace(NOTE_NUM, &n.to_string()));
                    }
                }
                inner.push_str("</div>");
            }
            let _ = write!(out, "<div class=\"sect\" data-cfg='{}'><div class=\"blocks\">{}</div></div>", esc(&cfg), inner);
        }
        // Footnote bodies, numbered in reference order.
        out.push_str("<div id=\"fn-src\">");
        for (id, n) in &self.fn_refs {
            if let Some(h) = self.footnotes.get(id) {
                let _ = write!(out, "<div class=\"fn\" data-fn=\"{n}\">{}</div>", h.replace(NOTE_NUM, &n.to_string()));
            }
        }
        out.push_str("</div>");
        for (i, h) in self.hf_html.iter().enumerate() {
            let _ = write!(out, "<template id=\"hf-{i}\">{h}</template>");
        }
        let meta = format!(
            "{{\"deftab\":{},\"compat\":{},\"evenOdd\":{},\"bg\":{},\"cjk\":{}}}",
            num(self.settings.default_tab), self.settings.compat_mode, self.settings.even_odd_headers,
            bg.map(|c| format!("\"{c}\"")).unwrap_or("null".into()), self.has_cjk
        );
        Ok(format!("<script>window.DOCMETA={meta};</script>{out}"))
    }

    fn prerender_notes(&mut self, rel_suffix: &str, foot: bool) {
        let main_rels = self.rels.clone();
        let Some(path) = main_rels.values().find(|r| r.kind.ends_with(rel_suffix)).map(|r| r.target.clone()) else { return };
        let Some(xml) = self.pkg.text(&path) else { return };
        let Ok(doc) = roxmltree::Document::parse(&xml) else { return };
        self.rels = self.pkg.rels_of(&path).unwrap_or_default();
        self.in_note = true;
        let tag = if foot { "footnote" } else { "endnote" };
        for n in doc.root_element().children().filter(|c| c.is_element() && name(*c) == tag) {
            if matches!(attr(n, "type"), Some("separator") | Some("continuationSeparator") | Some("continuationNotice")) { continue; }
            let Some(id) = attr(n, "id") else { continue };
            let mut blocks = vec![];
            flatten_blocks(n, &mut blocks);
            let html = self.render_blocks(&blocks);
            if foot { self.footnotes.insert(id.into(), html); } else { self.endnotes.insert(id.into(), html); }
        }
        self.in_note = false;
        self.rels = main_rels;
    }

    fn section_cfg(&mut self, sect: Option<Node>, prev: &mut HashMap<String, usize>) -> String {
        let mut w = 595.3; let mut h = 841.9;
        let (mut mt, mut mb, mut ml, mut mr, mut hd, mut ft, mut gut) = (72.0, 72.0, 72.0, 72.0, 36.0, 36.0, 0.0);
        let (mut cols, mut col_sp, mut col_sep) = (1u32, 36.0f32, false);
        let mut kind = "nextPage".to_string();
        let mut title_pg = false;
        let mut pg_start = String::from("null");
        let mut pg_fmt = String::from("decimal");
        let mut col_widths: Vec<(f32, f32)> = vec![];
        let mut grid = Grid::default();
        let mut vertical = false;
        let mut borders = String::new();
        if let Some(s) = sect {
            if let Some(n) = child(s, "pgSz") {
                if let Some(v) = attr(n, "w").and_then(tw) { w = v; }
                if let Some(v) = attr(n, "h").and_then(tw) { h = v; }
            }
            if let Some(n) = child(s, "pgMar") {
                let g = |k: &str, d: f32| attr(n, k).and_then(tw).unwrap_or(d);
                mt = g("top", mt); mb = g("bottom", mb); ml = g("left", ml); mr = g("right", mr);
                hd = g("header", hd); ft = g("footer", ft); gut = g("gutter", 0.0);
            }
            if let Some(n) = child(s, "cols") {
                cols = attr(n, "num").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                col_sp = attr(n, "space").and_then(tw).unwrap_or(36.0);
                col_sep = attr(n, "sep").is_some_and(|v| v == "1" || v == "true");
                for c in children(n, "col") {
                    col_widths.push((attr(c, "w").and_then(tw).unwrap_or(0.0), attr(c, "space").and_then(tw).unwrap_or(0.0)));
                }
                if !col_widths.is_empty() && attr(n, "equalWidth").is_some_and(|v| v == "0" || v == "false") {
                    cols = col_widths.len() as u32;
                } else {
                    col_widths.clear();
                }
            }
            if let Some(n) = child(s, "type") { kind = attr(n, "val").unwrap_or("nextPage").to_string(); }
            title_pg = child(s, "titlePg").is_some_and(on_off);
            if let Some(n) = child(s, "pgNumType") {
                if let Some(v) = attr(n, "start") { pg_start = v.parse::<i64>().map(|x| x.to_string()).unwrap_or("null".into()); }
                if let Some(v) = attr(n, "fmt") { pg_fmt = v.to_string(); }
            }
            if let Some(n) = child(s, "docGrid") {
                grid.kind = attr(n, "type").unwrap_or("default").to_string();
                grid.pitch = attr(n, "linePitch").and_then(tw).unwrap_or(18.0);
                grid.char_space = attr(n, "charSpace").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 4096.0).unwrap_or(0.0);
            }
            if let Some(n) = child(s, "textDirection") { vertical = matches!(attr(n, "val"), Some("tbRl") | Some("tbRlV")); }
            if let Some(n) = child(s, "pgBorders") {
                let b = Borders::parse(n);
                let off_page = attr(n, "offsetFrom") == Some("page");
                let side = |x: &Option<Border>| x.as_ref().map(|b| b.css()).unwrap_or("none".into());
                let space = |x: &Option<Border>| x.as_ref().map(|b| b.space).unwrap_or(0.0);
                borders = format!(",\"pgBorder\":{{\"t\":\"{}\",\"r\":\"{}\",\"b\":\"{}\",\"l\":\"{}\",\"st\":{},\"sr\":{},\"sb\":{},\"sl\":{},\"page\":{}}}",
                    side(&b.top), side(&b.right), side(&b.bottom), side(&b.left),
                    space(&b.top), space(&b.right), space(&b.bottom), space(&b.left), off_page);
            }
            for (tag, key) in [("headerReference", "h"), ("footerReference", "f")] {
                for r in children(s, tag) {
                    let ty = attr(r, "type").unwrap_or("default");
                    let Some(path) = attr(r, "id").and_then(|id| self.rels.get(id)).map(|r| r.target.clone()) else { continue };
                    let idx = self.render_hf(&path);
                    prev.insert(format!("{key}{ty}"), idx);
                }
            }
        }
        self.grid = grid;
        self.page_geom = (w, ml + gut, mr);
        let hf = |k: &str| prev.get(k).map(|v| v.to_string()).unwrap_or("null".into());
        let cw: Vec<String> = col_widths.iter().map(|(a, b)| format!("[{},{}]", num(*a), num(*b))).collect();
        format!(
            "{{\"w\":{},\"h\":{},\"mt\":{},\"mb\":{},\"ml\":{},\"mr\":{},\"hd\":{},\"ft\":{},\"cols\":{},\"colSp\":{},\"colSep\":{},\"colW\":[{}],\"type\":\"{}\",\"titlePg\":{},\"pgStart\":{},\"pgFmt\":\"{}\",\"vertical\":{},\"hdr\":{{\"default\":{},\"first\":{},\"even\":{}}},\"ftr\":{{\"default\":{},\"first\":{},\"even\":{}}}{}}}",
            num(w), num(h), num(mt), num(mb), num(ml + gut), num(mr), num(hd), num(ft), cols, num(col_sp), col_sep, cw.join(","), kind, title_pg,
            pg_start, pg_fmt, vertical, hf("hdefault"), hf("hfirst"), hf("heven"), hf("fdefault"), hf("ffirst"), hf("feven"), borders
        )
    }

    fn render_hf(&mut self, path: &str) -> usize {
        if let Some(i) = self.hf_parts.get(path) { return *i; }
        let saved = std::mem::replace(&mut self.rels, self.pkg.rels_of(path).unwrap_or_default());
        let saved_fields = std::mem::take(&mut self.fields);
        let html = match self.pkg.text(path) {
            Some(xml) => match roxmltree::Document::parse(&xml) {
                Ok(doc) => {
                    let mut blocks = vec![];
                    flatten_blocks(doc.root_element(), &mut blocks);
                    self.render_blocks(&blocks)
                }
                Err(_) => String::new(),
            },
            None => String::new(),
        };
        self.rels = saved;
        self.fields = saved_fields;
        self.hf_html.push(html);
        let i = self.hf_html.len() - 1;
        self.hf_parts.insert(path.to_string(), i);
        i
    }

    fn render_blocks(&mut self, nodes: &[Node]) -> String {
        let mut out = String::new();
        let def = self.styles.default_para.clone().unwrap_or_default();
        let styles_of: Vec<String> = nodes.iter().map(|n| {
            if name(*n) != "p" { return "\u{0}table".to_string(); }
            child(*n, "pPr").and_then(|p| child(p, "pStyle")).and_then(|s| attr(s, "val")).map(String::from).unwrap_or_else(|| def.clone())
        }).collect();
        for (i, n) in nodes.iter().enumerate() {
            match name(*n) {
                "p" => {
                    let prev = if i > 0 { styles_of.get(i - 1).cloned() } else { None };
                    let next = styles_of.get(i + 1).cloned();
                    self.render_paragraph(*n, prev.as_deref(), next.as_deref(), &mut out);
                    // Non-conforming but seen in the wild: a table nested directly in a paragraph.
                    for t in children(*n, "tbl") { out.push_str(&self.render_table(t)); }
                }
                "tbl" => out.push_str(&self.render_table(*n)),
                _ => {}
            }
        }
        out
    }

    // ---------------------------------------------------------------- paragraphs

    fn base_props(&self, style: Option<&str>) -> (PPr, RPr) {
        let (sp, sr) = self.styles.para_props(style);
        let mut p = self.styles.doc_ppr.clone();
        let mut r = self.styles.doc_rpr.clone();
        let is_default = style.is_none() || style == self.styles.default_para.as_deref();
        if let Some((tp, tr)) = self.tbl_ctx.last() {
            if is_default {
                p.merge(&sp); r.merge(&sr); p.merge(tp); r.merge(tr);
                return (p, r);
            }
            p.merge(tp); r.merge(tr);
        }
        p.merge(&sp);
        r.merge(&sr);
        (p, r)
    }

    fn render_paragraph(&mut self, pn: Node, prev_style: Option<&str>, next_style: Option<&str>, out: &mut String) {
        let direct = child(pn, "pPr").map(PPr::parse).unwrap_or_default();
        let style_id = direct.style.clone().or_else(|| self.styles.default_para.clone());
        let (base_p, base_r) = self.base_props(style_id.as_deref());
        let mut ppr = base_p.clone();
        ppr.merge(&direct);

        // Numbering: level paragraph properties sit between the style and direct formatting.
        let mut label: Option<(String, RPr, String)> = None;
        if let Some(nid) = ppr.num_id.clone().filter(|n| n != "0") {
            let ilvl = ppr.ilvl.unwrap_or(0).min(8) as usize;
            if let Some((abs, levels)) = self.numbering.levels(&nid, &self.styles) {
                let lvl = levels[ilvl].clone();
                let mut np = base_p.clone();
                np.merge(&lvl.ppr);
                np.merge(&direct);
                np.num_id = Some(nid.clone());
                ppr = np;
                label = Some(self.number_label(&nid, &abs, &levels, ilvl, &base_r, &direct));
            }
        }

        let mut mark = base_r.clone();
        if let Some(r) = child(pn, "pPr").and_then(|p| child(p, "rPr")) {
            mark.merge(&RPr::parse(r, &self.theme));
        }
        let mark_size = mark.size();

        let mut pb = ParaBuf::default();
        let mult = self.line_mode(&ppr);
        if let Some((text, lrpr, suff)) = &label {
            if lrpr.vanish != Some(true) {
                let css = self.run_css(lrpr, text.chars().any(is_cjk), mult.auto_mult());
                let _ = write!(pb.cur, "<span class=\"lbl\" style=\"{css}\">{}</span>", esc(text));
                match suff.as_str() {
                    "tab" => pb.cur.push_str("<span class=\"tab\"></span>"),
                    "space" => pb.cur.push(' '),
                    _ => {}
                }
                pb.has_text = true;
                self.note_size(&mut pb, lrpr, text);
            }
        }
        // Paragraph mark contributes to the line height.
        self.note_size(&mut pb, &mark, "");
        for c in pn.children().filter(|c| c.is_element()) {
            self.render_inline(c, &base_r, &mut pb, mult.auto_mult());
        }
        if !pb.has_text { pb.cur.push_str("<br>"); }
        let last = std::mem::take(&mut pb.cur);
        let mut pieces = std::mem::take(&mut pb.pieces);
        pieces.push((last, false));

        let ind_unit = mark_size; // char-based indents use the paragraph's font size
        let ind_left = ppr.ind_left_chars.map(|c| c * ind_unit).or(ppr.ind_left).unwrap_or(0.0);
        let ind_right = ppr.ind_right_chars.map(|c| c * ind_unit).or(ppr.ind_right).unwrap_or(0.0);
        let ind_first = ppr.ind_first_chars.map(|c| c * ind_unit).or(ppr.ind_first).unwrap_or(0.0);
        let line_unit = if self.grid_on() { self.grid.pitch } else { 12.0 };
        // HTML auto spacing: none before the first / after the last paragraph of a table cell.
        let in_cell = pn.parent().is_some_and(|c| name(c) == "tc");
        let is_block = |n: &Node| n.is_element() && matches!(name(*n), "p" | "tbl" | "sdt");
        let first_in_cell = in_cell && !pn.prev_siblings().skip(1).any(|n| is_block(&n));
        let last_in_cell = in_cell && !pn.next_siblings().skip(1).any(|n| is_block(&n));
        let html_auto = !self.settings.no_html_autospacing;
        let mut before = if ppr.before_auto == Some(true) { if html_auto && first_in_cell { 0.0 } else { 14.0 } } else { ppr.before_lines.map(|l| l * line_unit).or(ppr.before).unwrap_or(0.0) };
        let mut after = if ppr.after_auto == Some(true) { if html_auto && last_in_cell { 0.0 } else { 14.0 } } else { ppr.after_lines.map(|l| l * line_unit).or(ppr.after).unwrap_or(0.0) };
        if ppr.contextual == Some(true) {
            let me = style_id.as_deref().unwrap_or("");
            if prev_style == Some(me) { before = 0.0; }
            if next_style == Some(me) { after = 0.0; }
        }

        let mut css = String::new();
        let _ = write!(css, "font-size:{};", pt(mark_size));
        css.push_str(&format!("font-family:{};", self.font_stack(&mark, false)));
        if ind_left != 0.0 { let _ = write!(css, "margin-left:{};", pt(ind_left)); }
        if ind_right != 0.0 { let _ = write!(css, "margin-right:{};", pt(ind_right)); }
        if ind_first != 0.0 { let _ = write!(css, "text-indent:{};", pt(ind_first)); }
        match ppr.jc.as_deref() {
            Some("center") => css.push_str("text-align:center;"),
            Some("right") | Some("end") => css.push_str("text-align:right;"),
            Some("both") | Some("lowKashida") | Some("mediumKashida") | Some("highKashida") => css.push_str("text-align:justify;"),
            Some("distribute") | Some("thaiDistribute") => css.push_str("text-align:justify;text-align-last:justify;"),
            _ => {}
        }
        match mult {
            LineMode::Auto(m) => {
                let mut f = font_factor(mark.font_ascii.as_deref().unwrap_or("Times New Roman"));
                if let Some(ea) = mark.font_ea.as_deref() { if self.has_cjk { f = f.max(font_factor(ea)); } }
                let _ = write!(css, "line-height:{};", num(f * m));
            }
            _ => css.push_str(&mult.css(pb.max_natural, self)),
        }
        if let Some(c) = ppr.shd.as_deref().filter(|c| !c.is_empty()) { let _ = write!(css, "background-color:{c};"); }
        for (side, b) in [("top", &ppr.bdr_top), ("bottom", &ppr.bdr_bottom), ("left", &ppr.bdr_left), ("right", &ppr.bdr_right)] {
            if let Some(b) = b.as_ref().filter(|b| !b.is_none()) {
                let _ = write!(css, "border-{side}:{};padding-{side}:{};", b.css(), pt(b.space));
            }
        }
        if ppr.rtl == Some(true) { css.push_str("direction:rtl;"); }
        if ppr.auto_space_de == Some(false) { css.push_str("text-autospace:no-autospace;"); }

        let mut data = String::new();
        if ppr.keep_next == Some(true) { data.push_str(" data-kn=\"1\""); }
        if ppr.keep_lines == Some(true) { data.push_str(" data-kl=\"1\""); }
        if ppr.widow == Some(false) { data.push_str(" data-nowc=\"1\""); }
        if pieces.iter().any(|(h, _)| h.contains("class=\"tab")) {
            let mut tabs: Vec<String> = ppr.tabs.iter().flatten()
                .map(|t| format!("[{},\"{}\",\"{}\"]", num(t.pos), t.kind, t.leader)).collect();
            if ind_first < 0.0 { tabs.push(format!("[{},\"hang\",\"none\"]", num(ind_left))); }
            let _ = write!(data, " data-tabs='[{}]'", tabs.join(","));
        }
        if let Some(lvl) = outline_level(&ppr, style_id.as_deref(), &self.styles) { let _ = write!(data, " data-ol=\"{lvl}\""); }

        let n = pieces.len();
        let mut first_html = std::mem::take(&mut pb.prefix);
        for (i, (html, page_brk)) in pieces.into_iter().enumerate() {
            let content = if i == 0 { first_html.push_str(&html); std::mem::take(&mut first_html) } else { html };
            let is_first = i == 0;
            let is_last = i == n - 1;
            // An empty leading piece (paragraph that starts with a break) takes no space.
            if !is_last && content.trim().is_empty() && is_first {
                out.push_str(if page_brk { "<div class=\"pb\"></div>" } else { "<div class=\"cb\"></div>" });
                continue;
            }
            let mut pcss = css.clone();
            if is_first && before != 0.0 { let _ = write!(pcss, "padding-top:{};", pt(before)); }
            if is_last && after != 0.0 { let _ = write!(pcss, "padding-bottom:{};", pt(after)); }
            if !is_first { pcss.push_str("text-indent:0;"); }
            let pbb = if is_first && ppr.page_break_before == Some(true) { " data-pbb=\"1\"" } else { "" };
            let kn = if !is_last { "" } else { &data };
            let tabs_only = if is_last { String::new() } else { data.split(" data-").filter(|s| s.starts_with("tabs")).map(|s| format!(" data-{s}")).collect() };
            let _ = write!(out, "<div class=\"p\" style=\"{pcss}\"{pbb}{kn}{tabs_only}>{}</div>",
                if content.is_empty() { "<br>" } else { &content });
            if !is_last {
                out.push_str(if page_brk { "<div class=\"pb\"></div>" } else { "<div class=\"cb\"></div>" });
            }
        }
    }

    fn grid_on(&self) -> bool {
        matches!(self.grid.kind.as_str(), "lines" | "linesAndChars" | "snapToChars")
    }

    fn line_mode(&self, ppr: &PPr) -> LineMode {
        let snap = self.grid_on() && ppr.snap_to_grid != Some(false);
        let rule = ppr.line_rule.as_deref().unwrap_or("auto");
        let line = ppr.line.unwrap_or(240.0);
        match rule {
            "exact" => LineMode::Exact(line / 20.0),
            "atLeast" => LineMode::AtLeast(line / 20.0, if snap { Some(self.grid.pitch) } else { None }),
            _ => {
                let m = line / 240.0;
                if snap { LineMode::Grid(m, self.grid.pitch) } else { LineMode::Auto(m) }
            }
        }
    }

    fn note_size(&self, pb: &mut ParaBuf, rpr: &RPr, text: &str) {
        let mut size = rpr.size();
        if matches!(rpr.vert_align.as_deref(), Some("superscript") | Some("subscript")) { size *= 0.67; }
        let mut f = font_factor(rpr.font_ascii.as_deref().unwrap_or("Times New Roman"));
        if text.chars().any(is_cjk) || text.is_empty() {
            if let Some(ea) = rpr.font_ea.as_deref() {
                let fe = font_factor(ea);
                f = if text.is_empty() { f.max(fe) } else { fe.max(f) };
            }
        }
        pb.max_natural = pb.max_natural.max(size * f);
    }

    fn number_label(&mut self, nid: &str, abs: &str, levels: &[Level], ilvl: usize, base_r: &RPr, direct: &PPr) -> (String, RPr, String) {
        let first_use = self.nums_seen.insert(nid.to_string());
        let overrides = self.numbering.nums.get(nid).map(|n| n.overrides.clone()).unwrap_or_default();
        let ctr = self.counters.entry(abs.to_string()).or_insert([None; 9]);
        if first_use {
            for (i, (start, _)) in &overrides {
                if let Some(s) = start { if (*i as usize) < 9 { ctr[*i as usize] = Some(s - 1); } }
            }
        }
        let lvl = &levels[ilvl];
        ctr[ilvl] = Some(ctr[ilvl].map(|v| v + 1).unwrap_or(lvl.start));
        for j in ilvl + 1..9 {
            let restart = levels[j].restart.unwrap_or(ilvl as u32 + 1);
            if restart != 0 && restart as usize <= ilvl + 1 { ctr[j] = None; }
        }
        let snapshot = *ctr;
        let mut text = String::new();
        let mut chars = lvl.text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '%' {
                if let Some(d) = chars.peek().and_then(|d| d.to_digit(10)) {
                    chars.next();
                    let k = (d as usize).saturating_sub(1).min(8);
                    let v = snapshot[k].unwrap_or(levels[k].start);
                    let fmt = if lvl.is_lgl && k < ilvl { "decimal" } else { levels[k].fmt.as_str() };
                    text.push_str(&format_number(v, fmt));
                    continue;
                }
            }
            text.push(c);
        }
        let mut r = base_r.clone();
        // The paragraph mark's direct formatting also applies to the number.
        let _ = direct;
        r.merge(&lvl.rpr);
        r.u = None; r.highlight = None; r.shd = None;
        if lvl.fmt == "bullet" {
            let font = lvl.rpr.font_ascii.clone().unwrap_or_default();
            if font.to_lowercase().contains("symbol") || font.to_lowercase().contains("wingdings") {
                text = text.chars().map(|c| symbol_char(&font, c as u32)).collect();
                r.font_ascii = None;
                r.font_ea = None;
            } else if text.chars().any(|c| (0xF000..=0xF0FF).contains(&(c as u32))) {
                text = text.chars().map(|c| symbol_char("symbol", c as u32)).collect();
            }
        }
        (text, r, lvl.suff.clone())
    }

    // ---------------------------------------------------------------- inline content

    fn hidden(&self) -> bool {
        self.fields.iter().any(|f| !f.in_result || f.replaced)
    }

    fn render_inline(&mut self, n: Node, base: &RPr, pb: &mut ParaBuf, mult: Option<f32>) {
        match name(n) {
            "r" => self.render_run(n, base, pb, mult),
            "hyperlink" => {
                let href = attr(n, "id").and_then(|id| self.rels.get(id)).map(|r| r.target.clone())
                    .or_else(|| attr(n, "anchor").map(|a| format!("#{a}")));
                let open = href.as_ref().map(|h| format!("<a class=\"hl\" href=\"{}\">", esc(h)));
                if let Some(o) = &open { pb.cur.push_str(o); }
                for c in n.children().filter(|c| c.is_element()) { self.render_inline(c, base, pb, mult); }
                if open.is_some() { pb.cur.push_str("</a>"); }
            }
            "fldSimple" => {
                let instr = attr(n, "instr").unwrap_or("").trim().to_uppercase();
                if let Some(cls) = page_field(&instr) {
                    if !self.hidden() {
                        let r = descendant(n, "rPr").map(|r| { let mut b = base.clone(); b.merge(&self.resolve_rpr(r)); b }).unwrap_or(base.clone());
                        let css = self.run_css(&r, false, mult);
                        let _ = write!(pb.cur, "<span style=\"{css}\"><span class=\"{cls}\" data-fmt=\"{}\">1</span></span>", field_format(&instr));
                        pb.has_text = true;
                    }
                } else {
                    for c in n.children().filter(|c| c.is_element()) { self.render_inline(c, base, pb, mult); }
                }
            }
            "ins" | "moveTo" | "smartTag" | "customXml" | "dir" | "bdo" => {
                for c in n.children().filter(|c| c.is_element()) { self.render_inline(c, base, pb, mult); }
            }
            "sdt" => {
                if let Some(sc) = child(n, "sdtContent") {
                    for c in sc.children().filter(|c| c.is_element()) { self.render_inline(c, base, pb, mult); }
                }
            }
            "bookmarkStart" => {
                if let Some(nm) = attr(n, "name") { let _ = write!(pb.cur, "<span class=\"bm\" id=\"{}\"></span>", esc(nm)); }
            }
            "oMathPara" | "oMath" => {
                let mut t = String::new();
                for x in n.descendants().filter(|d| d.is_element() && name(*d) == "t") { t.push_str(x.text().unwrap_or("")); }
                if !t.is_empty() && !self.hidden() {
                    let css = self.run_css(base, false, mult);
                    let _ = write!(pb.cur, "<span class=\"math\" style=\"{css}\">{}</span>", esc(&t));
                    pb.has_text = true;
                }
            }
            "AlternateContent" => {
                if let Some(c) = child(n, "Choice").or_else(|| child(n, "Fallback")) {
                    for x in c.children().filter(|c| c.is_element()) { self.render_inline(x, base, pb, mult); }
                }
            }
            _ => {}
        }
    }

    fn resolve_rpr(&self, r: Node) -> RPr {
        let direct = RPr::parse(r, &self.theme);
        let mut out = RPr::default();
        let cs = direct.style.clone().or_else(|| self.styles.default_char.clone());
        if let Some(s) = cs { out.merge(&self.styles.char_props(&s)); }
        out.merge(&direct);
        out
    }

    fn render_run(&mut self, rn: Node, base: &RPr, pb: &mut ParaBuf, mult: Option<f32>) {
        let mut rpr = base.clone();
        match child(rn, "rPr") {
            Some(r) => rpr.merge(&self.resolve_rpr(r)),
            None => if let Some(s) = self.styles.default_char.clone() { rpr.merge(&self.styles.char_props(&s)); },
        }
        let vanish = rpr.vanish == Some(true);
        let text_all: String = rn.descendants().filter(|d| d.is_element() && name(*d) == "t").filter_map(|d| d.text()).collect();
        let cjk = text_all.chars().any(is_cjk);
        if cjk { self.has_cjk = true; }
        let css = self.run_css(&rpr, cjk, mult);
        let mut buf = String::new();
        let mut any = false;

        macro_rules! flush { () => {
            if !buf.is_empty() {
                let _ = write!(pb.cur, "<span style=\"{css}\">{buf}</span>");
                buf.clear();
            }
        }; }

        for c in rn.children().filter(|c| c.is_element()) {
            match name(c) {
                "fldChar" => {
                    match attr(c, "fldCharType") {
                        Some("begin") => self.fields.push(Field::default()),
                        Some("separate") => {
                            let hidden_outer = self.fields.len() > 1 && self.fields[..self.fields.len() - 1].iter().any(|f| !f.in_result || f.replaced);
                            if let Some(f) = self.fields.last_mut() {
                                f.in_result = true;
                                let instr = f.instr.trim().to_uppercase();
                                if let Some(cls) = page_field(&instr) {
                                    f.replaced = true;
                                    if !hidden_outer && !vanish {
                                        let _ = write!(buf, "<span class=\"{cls}\" data-fmt=\"{}\">1</span>", field_format(&instr));
                                        any = true;
                                    }
                                }
                            }
                        }
                        Some("end") => {
                            if let Some(f) = self.fields.pop() {
                                // A page field without cached result still shows a number.
                                if !f.in_result && !self.hidden() && !vanish {
                                    let instr = f.instr.trim().to_uppercase();
                                    if let Some(cls) = page_field(&instr) {
                                        let _ = write!(buf, "<span class=\"{cls}\" data-fmt=\"{}\">1</span>", field_format(&instr));
                                        any = true;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                "instrText" => {
                    if let Some(f) = self.fields.last_mut() { if !f.in_result { f.instr.push_str(c.text().unwrap_or("")); } }
                }
                _ if self.hidden() || vanish => {}
                "t" => {
                    let t = c.text().unwrap_or("");
                    if !t.is_empty() {
                        buf.push_str(&self.grid_text(t, &rpr));
                        any = true;
                    }
                }
                "delText" => {}
                "tab" => { buf.push_str("<span class=\"tab\"></span>"); any = true; }
                "ptab" => {
                    let _ = write!(buf, "<span class=\"tab\" data-ptab=\"{}\" data-lead=\"{}\"></span>",
                        attr(c, "alignment").unwrap_or("left"), attr(c, "leader").unwrap_or("none"));
                    any = true;
                }
                "br" => match attr(c, "type") {
                    Some("page") => { flush!(); pb.brk(true); any = false; }
                    Some("column") => { flush!(); pb.brk(false); any = false; }
                    _ => { buf.push_str("<br>"); any = true; }
                },
                "cr" => { buf.push_str("<br>"); any = true; }
                "noBreakHyphen" => { buf.push('\u{2011}'); any = true; }
                "softHyphen" => buf.push_str("&shy;"),
                "sym" => {
                    let font = attr(c, "font").unwrap_or("Symbol");
                    let code = attr(c, "char").and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(0x2022);
                    buf.push(symbol_char(font, code));
                    any = true;
                }
                "drawing" => {
                    let (html, floating) = self.render_drawing(c);
                    if floating { pb.prefix.push_str(&html); } else { buf.push_str(&html); any = true; }
                }
                "pict" | "object" => {
                    let (html, floating) = self.render_vml(c);
                    if floating { pb.prefix.push_str(&html); } else if !html.is_empty() { buf.push_str(&html); any = true; }
                }
                "AlternateContent" => {
                    if let Some(ch) = child(c, "Choice").or_else(|| child(c, "Fallback")) {
                        for x in ch.children().filter(|x| x.is_element()) {
                            let (html, floating) = match name(x) {
                                "drawing" => self.render_drawing(x),
                                "pict" | "object" => self.render_vml(x),
                                _ => (String::new(), false),
                            };
                            if floating { pb.prefix.push_str(&html); } else if !html.is_empty() { buf.push_str(&html); any = true; }
                        }
                    }
                }
                "footnoteReference" | "endnoteReference" => {
                    let id = attr(c, "id").unwrap_or("").to_string();
                    let foot = name(c) == "footnoteReference";
                    let list = if foot { &mut self.fn_refs } else { &mut self.en_refs };
                    let n = list.len() + 1;
                    list.push((id, n));
                    let label = if foot { n.to_string() } else { roman(n as i64, false) };
                    let cls = if foot { "fnref" } else { "enref" };
                    let _ = write!(buf, "<span class=\"{cls}\" data-fn=\"{n}\">{label}</span>");
                    any = true;
                }
                "footnoteRef" | "endnoteRef" => { buf.push_str(NOTE_NUM); any = true; }
                "ruby" => {
                    let base_t: String = child(c, "rubyBase").map(|b| b.descendants().filter(|d| d.is_element() && name(*d) == "t").filter_map(|d| d.text()).collect()).unwrap_or_default();
                    let rt: String = child(c, "rt").map(|b| b.descendants().filter(|d| d.is_element() && name(*d) == "t").filter_map(|d| d.text()).collect()).unwrap_or_default();
                    let rt_size = child(c, "rubyPr").and_then(|p| child(p, "hps")).and_then(|h| attr(h, "val")).and_then(|v| v.parse::<f32>().ok()).map(|v| v / 2.0);
                    let rs = rt_size.map(|s| format!(" style=\"font-size:{}\"", pt(s))).unwrap_or_default();
                    let _ = write!(buf, "<ruby>{}<rt{rs}>{}</rt></ruby>", esc(&base_t), esc(&rt));
                    any = true;
                }
                _ => {}
            }
        }
        if any { pb.has_text = true; }
        if !buf.is_empty() {
            self.note_size(pb, &rpr, &text_all);
            flush!();
        }
    }

    /// Apply character-grid spacing to East Asian characters ("linesAndChars").
    fn grid_text(&self, t: &str, rpr: &RPr) -> String {
        if self.grid.kind != "linesAndChars" || self.grid.char_space.abs() < 0.01 || !t.chars().any(is_cjk) {
            return esc(t);
        }
        let _ = rpr;
        let mut out = String::new();
        let mut seg = String::new();
        let mut seg_cjk = false;
        let ls = pt(self.grid.char_space);
        let push = |seg: &mut String, cjk: bool, out: &mut String| {
            if seg.is_empty() { return; }
            if cjk { let _ = write!(out, "<span style=\"letter-spacing:{ls}\">{}</span>", esc(seg)); } else { out.push_str(&esc(seg)); }
            seg.clear();
        };
        for ch in t.chars() {
            let c = is_cjk(ch);
            if c != seg_cjk { push(&mut seg, seg_cjk, &mut out); seg_cjk = c; }
            seg.push(ch);
        }
        push(&mut seg, seg_cjk, &mut out);
        out
    }

    fn font_stack(&self, r: &RPr, ea_first: bool) -> String {
        font_stack(r.font_ascii.as_deref(), r.font_ea.as_deref(), ea_first || r.hint.as_deref() == Some("eastAsia"))
    }

    fn run_css(&self, r: &RPr, cjk: bool, mult: Option<f32>) -> String {
        let mut s = String::new();
        let mut size = r.size();
        let va = r.vert_align.as_deref();
        if matches!(va, Some("superscript") | Some("subscript")) { size *= 0.67; }
        let _ = write!(s, "font-family:{};font-size:{};", self.font_stack(r, false), pt(size));
        if let Some(m) = mult {
            let mut f = font_factor(r.font_ascii.as_deref().unwrap_or("Times New Roman"));
            if cjk { if let Some(ea) = r.font_ea.as_deref() { f = f.max(font_factor(ea)); } }
            let _ = write!(s, "line-height:{};", num(f * m));
        }
        if r.b == Some(true) { s.push_str("font-weight:bold;"); }
        if r.i == Some(true) { s.push_str("font-style:italic;"); }
        if let Some(c) = r.color.as_deref().filter(|c| !c.is_empty()) { let _ = write!(s, "color:{c};"); }
        let mut deco = vec![];
        let mut deco_style = "";
        let mut thick = false;
        if let Some(u) = r.u.as_deref().filter(|u| *u != "none") {
            deco.push("underline");
            deco_style = match u {
                "double" => "double",
                "dotted" | "dottedHeavy" => "dotted",
                "dash" | "dashedHeavy" | "dashLong" | "dashLongHeavy" | "dotDash" | "dotDotDash" | "dashDotHeavy" => "dashed",
                "wave" | "wavyHeavy" | "wavyDouble" => "wavy",
                _ => "",
            };
            thick = u.contains("Heavy") || u == "thick";
        }
        if r.strike == Some(true) || r.dstrike == Some(true) { deco.push("line-through"); }
        if !deco.is_empty() {
            let _ = write!(s, "text-decoration:{}", deco.join(" "));
            if !deco_style.is_empty() { let _ = write!(s, " {deco_style}"); }
            if let Some(uc) = &r.u_color { let _ = write!(s, " {uc}"); }
            s.push(';');
            if thick { s.push_str("text-decoration-thickness:2px;"); }
            if r.dstrike == Some(true) && r.u.is_none() { s.push_str("text-decoration-style:double;"); }
        }
        if let Some(h) = r.highlight.as_deref().filter(|c| !c.is_empty()) {
            let _ = write!(s, "background-color:{h};");
        } else if let Some(h) = r.shd.as_deref().filter(|c| !c.is_empty()) {
            let _ = write!(s, "background-color:{h};");
        }
        match va {
            Some("superscript") => s.push_str("vertical-align:super;"),
            Some("subscript") => s.push_str("vertical-align:sub;"),
            _ => if let Some(p) = r.position.filter(|p| *p != 0.0) { let _ = write!(s, "vertical-align:{};", pt(p)); },
        }
        if let Some(sp) = r.spacing.filter(|v| *v != 0.0) { let _ = write!(s, "letter-spacing:{};", pt(sp)); }
        if r.caps == Some(true) { s.push_str("text-transform:uppercase;"); }
        if r.small_caps == Some(true) { s.push_str("font-variant:small-caps;"); }
        if let Some(sc) = r.scale.filter(|v| (*v - 100.0).abs() > 0.5) {
            let _ = write!(s, "display:inline-block;transform:scaleX({});transform-origin:left;text-indent:0;", num(sc / 100.0));
        }
        if let Some(em) = r.em.as_deref().filter(|e| *e != "none") {
            let mark = match em { "comma" => "filled sesame", "circle" => "open circle", "underDot" => "filled dot", _ => "filled dot" };
            let _ = write!(s, "-webkit-text-emphasis:{mark};text-emphasis:{mark};");
            if em == "underDot" { s.push_str("text-emphasis-position:under;"); }
        }
        if let Some(b) = r.bdr.as_ref().filter(|b| !b.is_none()) { let _ = write!(s, "border:{};", b.css()); }
        if r.outline == Some(true) { s.push_str("-webkit-text-stroke:0.5px currentColor;color:transparent;"); }
        s
    }

    // ---------------------------------------------------------------- tables

    fn render_table(&mut self, tbl: Node) -> String {
        let direct = child(tbl, "tblPr").map(TblPr::parse).unwrap_or_default();
        let (mut tp, style_pp, style_rp, style_tc, cond) = self.styles.table_style(direct.style.as_deref());
        tp.merge(&direct);
        let look = tp.look.unwrap_or(0x04A0);
        let mut grid: Vec<f32> = child(tbl, "tblGrid").map(|g| children(g, "gridCol").filter_map(|c| attr(c, "w").and_then(tw)).collect()).unwrap_or_default();
        // An auto-fit table whose grid is wider than its stated width is fitted to that width.
        if tp.layout_fixed != Some(true) {
            if let Some((w, k)) = tp.width.as_ref() {
                let sum: f32 = grid.iter().sum();
                if k == "dxa" && *w > 0.0 && sum > *w * 1.02 {
                    let f = *w / sum;
                    for g in grid.iter_mut() { *g *= f; }
                }
            }
        }

        struct Cell<'a, 'i> { node: Node<'a, 'i>, col: usize, span: usize, tcpr: TcPr, rowspan: usize }
        let mut rows: Vec<Node> = vec![];
        flatten_tag(tbl, "tr", &mut rows);
        let mut matrix: Vec<Vec<Cell>> = vec![];
        let mut row_meta = vec![];
        let mut ncols = grid.len();
        for r in &rows {
            let trpr = child(*r, "trPr");
            let gb: usize = trpr.and_then(|t| child(t, "gridBefore")).and_then(|g| attr(g, "val")).and_then(|v| v.parse().ok()).unwrap_or(0);
            let ga: usize = trpr.and_then(|t| child(t, "gridAfter")).and_then(|g| attr(g, "val")).and_then(|v| v.parse().ok()).unwrap_or(0);
            let mut tcs = vec![];
            flatten_tag(*r, "tc", &mut tcs);
            let mut col = gb;
            let mut cells = vec![];
            for tc in tcs {
                let tcpr = child(tc, "tcPr").map(TcPr::parse).unwrap_or_default();
                let span = tcpr.span.unwrap_or(1).max(1);
                cells.push(Cell { node: tc, col, span, tcpr, rowspan: 1 });
                col += span;
            }
            ncols = ncols.max(col + ga);
            row_meta.push((trpr, gb, ga));
            matrix.push(cells);
        }
        // Vertical merges -> rowspan
        for ri in 0..matrix.len() {
            for ci in 0..matrix[ri].len() {
                if matrix[ri][ci].tcpr.vmerge.as_deref() != Some("restart") { continue; }
                let col = matrix[ri][ci].col;
                let mut span = 1;
                for rj in ri + 1..matrix.len() {
                    if matrix[rj].iter().any(|c| c.col == col && c.tcpr.vmerge.as_deref() == Some("continue")) { span += 1; } else { break; }
                }
                matrix[ri][ci].rowspan = span;
            }
        }
        let nrows = matrix.len();
        let total: f32 = grid.iter().sum();
        let def_mar = Margins { top: Some(0.0), left: Some(5.4), bottom: Some(0.0), right: Some(5.4) };
        let mut tmar = def_mar.clone();
        tmar.merge(&tp.cell_mar);

        let mut css = String::from("border-collapse:collapse;");
        match tp.width.as_ref() {
            Some((w, k)) if k == "pct" && *w > 0.0 => { let _ = write!(css, "width:{}%;", num(*w)); }
            Some((w, k)) if k == "dxa" && *w > 0.0 && grid.is_empty() => { let _ = write!(css, "width:{};", pt(*w)); }
            _ => if total > 0.0 { let _ = write!(css, "width:{};table-layout:fixed;", pt(total)); },
        }
        let mut ind = tp.ind.unwrap_or(0.0);
        if self.settings.compat_mode < 15 { ind -= tmar.left.unwrap_or(5.4); }
        // Floating table: horizontal position (kept in the text flow vertically).
        let float_x = if self.tbl_ctx.is_empty() { child(tbl, "tblPr").and_then(|p| child(p, "tblpPr")) } else { None };
        if let Some(fp) = float_x {
            let (pw, ml, mr) = self.page_geom;
            let anchor = attr(fp, "horzAnchor").unwrap_or("text");
            let (origin, span) = match anchor { "page" => (-ml, pw), "margin" => (0.0, pw - ml - mr), _ => (0.0, pw - ml - mr) };
            let tw_total = match tp.width.as_ref() { Some((w, k)) if k == "dxa" && *w > 0.0 => *w, _ => total };
            if let Some(spec) = attr(fp, "tblpXSpec") {
                ind = origin + match spec { "center" => (span - tw_total) / 2.0, "right" | "outside" => span - tw_total, _ => 0.0 };
            } else if let Some(x) = attr(fp, "tblpX").and_then(tw) {
                ind = origin + x;
            }
            if tp.jc.as_deref().is_some() { tp.jc = None; }
        }
        match tp.jc.as_deref() {
            Some("center") => css.push_str("margin-left:auto;margin-right:auto;"),
            Some("right") | Some("end") => css.push_str("margin-left:auto;"),
            _ => if ind != 0.0 { let _ = write!(css, "margin-left:{};", pt(ind)); },
        }
        let mut out = format!("<table class=\"t\" style=\"{css}\">");
        if !grid.is_empty() {
            out.push_str("<colgroup>");
            for g in &grid { let _ = write!(out, "<col style=\"width:{}\">", pt(*g)); }
            for _ in grid.len()..ncols { out.push_str("<col>"); }
            out.push_str("</colgroup>");
        }
        out.push_str("<tbody>");
        let has = |bit: u32| look & bit != 0;
        let first_row = has(0x20);
        for (ri, cells) in matrix.iter().enumerate() {
            let (trpr, gb, ga) = row_meta[ri];
            let mut tr_attr = String::new();
            let mut tr_css = String::new();
            if let Some(t) = trpr {
                if let Some(h) = child(t, "trHeight") {
                    if let Some(v) = attr(h, "val").and_then(tw) {
                        let _ = write!(tr_css, "height:{};", pt(v));
                        if attr(h, "hRule") == Some("exact") { tr_attr.push_str(" data-exact=\"1\""); }
                    }
                }
                if child(t, "tblHeader").is_some_and(on_off) { tr_attr.push_str(" class=\"thr\""); }
                if child(t, "cantSplit").is_some_and(on_off) { tr_attr.push_str(" data-cs=\"1\""); }
            }
            let _ = write!(out, "<tr{tr_attr} style=\"{tr_css}\">");
            if gb > 0 { let _ = write!(out, "<td class=\"gap\" colspan=\"{gb}\"></td>"); }
            for cell in cells {
                if cell.tcpr.vmerge.as_deref() == Some("continue") { continue; }
                let last_col = cell.col + cell.span >= ncols - ga;
                let last_row = ri + cell.rowspan >= nrows;
                let mut kinds: Vec<&str> = vec!["wholeTable"];
                let data_ri = if first_row { ri as i64 - 1 } else { ri as i64 };
                let data_ci = if has(0x80) { cell.col as i64 - 1 } else { cell.col as i64 };
                if !has(0x400) && data_ci >= 0 { kinds.push(if data_ci % 2 == 0 { "band1Vert" } else { "band2Vert" }); }
                if !has(0x200) && data_ri >= 0 && !(has(0x40) && last_row) { kinds.push(if data_ri % 2 == 0 { "band1Horz" } else { "band2Horz" }); }
                if has(0x80) && cell.col == 0 { kinds.push("firstCol"); }
                if has(0x100) && last_col { kinds.push("lastCol"); }
                if first_row && ri == 0 { kinds.push("firstRow"); }
                if has(0x40) && last_row && ri > 0 { kinds.push("lastRow"); }
                if first_row && ri == 0 && cell.col == 0 && has(0x80) { kinds.push("nwCell"); }
                if first_row && ri == 0 && last_col && has(0x100) { kinds.push("neCell"); }
                let mut tcp = style_tc.clone();
                let mut cpp = style_pp.clone();
                let mut crp = style_rp.clone();
                for k in &kinds {
                    if let Some((_, f)) = cond.iter().find(|(ck, _)| ck == k) {
                        tcp.merge(&f.tcpr); cpp.merge(&f.ppr); crp.merge(&f.rpr);
                    }
                }
                tcp.merge(&cell.tcpr);
                let b = &tcp.borders;
                let tb = &tp.borders;
                let pick = |own: &Option<Border>, outer: bool, edge: &Option<Border>, inner: &Option<Border>| -> String {
                    own.clone().or_else(|| if outer { edge.clone() } else { inner.clone() }).map(|x| x.css()).unwrap_or("none".into())
                };
                let mut ccss = String::new();
                let _ = write!(ccss, "border-top:{};border-bottom:{};border-left:{};border-right:{};",
                    pick(&b.top, ri == 0, &tb.top, &tb.inside_h),
                    pick(&b.bottom, last_row, &tb.bottom, &tb.inside_h),
                    pick(&b.left, cell.col == 0, &tb.left, &tb.inside_v),
                    pick(&b.right, last_col, &tb.right, &tb.inside_v));
                let mut m = tmar.clone();
                m.merge(&tcp.mar);
                let _ = write!(ccss, "padding:{} {} {} {};", pt(m.top.unwrap_or(0.0)), pt(m.right.unwrap_or(5.4)), pt(m.bottom.unwrap_or(0.0)), pt(m.left.unwrap_or(5.4)));
                if let Some(c) = tcp.shd.as_deref().or(tp.shd.as_deref()).filter(|c| !c.is_empty()) { let _ = write!(ccss, "background-color:{c};"); }
                let _ = write!(ccss, "vertical-align:{};", match tcp.valign.as_deref() { Some("center") => "middle", Some("bottom") => "bottom", _ => "top" });
                if tcp.no_wrap == Some(true) { ccss.push_str("white-space:nowrap;"); }
                if matches!(tcp.vertical_text.as_deref(), Some("tbRl") | Some("tbRlV") | Some("tbV")) { ccss.push_str("writing-mode:vertical-rl;"); }
                if matches!(tcp.vertical_text.as_deref(), Some("btLr")) { ccss.push_str("writing-mode:vertical-rl;transform:rotate(180deg);"); }
                let mut span_attr = String::new();
                if cell.span > 1 { let _ = write!(span_attr, " colspan=\"{}\"", cell.span); }
                if cell.rowspan > 1 { let _ = write!(span_attr, " rowspan=\"{}\"", cell.rowspan); }

                let mut blocks = vec![];
                flatten_blocks(cell.node, &mut blocks);
                self.tbl_ctx.push((cpp, crp));
                let inner = self.render_blocks(&blocks);
                self.tbl_ctx.pop();
                let _ = write!(out, "<td{span_attr} style=\"{ccss}\">{inner}</td>");
            }
            if ga > 0 { let _ = write!(out, "<td class=\"gap\" colspan=\"{ga}\"></td>"); }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table>");
        out
    }

    // ---------------------------------------------------------------- drawings

    fn image_src(&mut self, rid: &str) -> Option<(String, bool)> {
        let rel = self.rels.get(rid)?.clone();
        if rel.external {
            // Linked (not embedded) picture: only web addresses can be shown.
            let t = rel.target.to_ascii_lowercase();
            if t.starts_with("http://") || t.starts_with("https://") { return Some((rel.target, true)); }
            return Some(("リンクされた画像".to_string(), false));
        }
        if let Some(c) = self.image_cache.get(&rel.target) { return Some((c.clone(), true)); }
        let bytes = self.pkg.bytes(&rel.target)?;
        let ext = rel.target.rsplit('.').next().unwrap_or("").to_lowercase();
        let mime = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" | "jpe" => "image/jpeg",
            "gif" => "image/gif",
            "bmp" | "dib" => "image/bmp",
            "svg" => "image/svg+xml",
            "webp" => "image/webp",
            "tif" | "tiff" => "image/tiff",
            "ico" => "image/x-icon",
            _ => return Some((ext.to_uppercase(), false)), // EMF/WMF etc: not displayable
        };
        let uri = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes));
        self.image_cache.insert(rel.target.clone(), uri.clone());
        Some((uri, true))
    }

    fn picture_html(&mut self, blip_holder: Node, w: f32, h: f32, extra_css: &str) -> String {
        // Prefer the SVG variant when present.
        let svg = blip_holder.descendants().find(|d| d.is_element() && name(*d) == "svgBlip").and_then(|b| attr(b, "embed"));
        let blip = blip_holder.descendants().find(|d| d.is_element() && name(*d) == "blip");
        let rid = svg.or_else(|| blip.and_then(|b| attr(b, "embed").or(attr(b, "link"))));
        let mut css = format!("width:{};height:{};{extra_css}", pt(w), pt(h));
        if let Some(src) = blip_holder.descendants().find(|d| d.is_element() && name(*d) == "srcRect") {
            let g = |k: &str| attr(src, k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 1000.0;
            let (l, t, r, b) = (g("l"), g("t"), g("r"), g("b"));
            if l != 0.0 || t != 0.0 || r != 0.0 || b != 0.0 {
                let _ = write!(css, "object-fit:fill;clip-path:inset(0);");
                // Emulate cropping by scaling the image inside a clipped box.
                if let Some((uri, true)) = rid.and_then(|r| self.image_src(r)) {
                    let sw = 100.0 / (100.0 - l - r).max(1.0);
                    let sh = 100.0 / (100.0 - t - b).max(1.0);
                    return format!("<span class=\"crop\" style=\"{css}\"><img src=\"{uri}\" style=\"width:{}%;height:{}%;left:{}%;top:{}%\"></span>",
                        num(sw * 100.0), num(sh * 100.0), num(-l * sw), num(-t * sh));
                }
            }
        }
        match rid.and_then(|r| self.image_src(r)) {
            Some((uri, true)) => format!("<img class=\"img\" src=\"{}\" style=\"{css}\" alt=\"\">", esc(&uri)),
            Some((kind, false)) => format!("<span class=\"ph\" style=\"{css}\">{kind}</span>"),
            None => format!("<span class=\"ph\" style=\"{css}\"></span>"),
        }
    }

    fn dml_color(&self, n: Node) -> Option<String> {
        if let Some(c) = child(n, "srgbClr").and_then(|c| attr(c, "val")) { return Some(format!("#{c}")); }
        if let Some(c) = child(n, "schemeClr").and_then(|c| attr(c, "val")) { return self.theme.scheme_color(c); }
        if let Some(c) = child(n, "sysClr").and_then(|c| attr(c, "lastClr")) { return Some(format!("#{c}")); }
        if let Some(c) = child(n, "prstClr").and_then(|c| attr(c, "val")) { return Some(c.to_string()); }
        None
    }

    /// Fill and outline of a DrawingML shape: (fill, stroke colour, stroke width pt).
    fn dml_paint(&self, sp_pr: Option<Node>, style: Option<Node>, is_line: bool) -> (Option<String>, Option<String>, f32) {
        let mut fill: Option<Option<String>> = None;
        let mut stroke: Option<Option<String>> = None;
        let mut width = 0.75;
        if let Some(sp) = sp_pr {
            if let Some(f) = child(sp, "solidFill") { fill = Some(self.dml_color(f)); }
            if child(sp, "noFill").is_some() { fill = Some(None); }
            if let Some(g) = child(sp, "gradFill") { fill = Some(descendant(g, "gs").and_then(|gs| self.dml_color(gs))); }
            if let Some(ln) = child(sp, "ln") {
                if let Some(w) = attr(ln, "w").and_then(emu) { width = w; }
                if child(ln, "noFill").is_some() { stroke = Some(None); }
                else if let Some(f) = child(ln, "solidFill") { stroke = Some(self.dml_color(f)); }
            }
        }
        if let Some(st) = style {
            let r = |n: &str| child(st, n).filter(|f| attr(*f, "idx") != Some("0")).and_then(|f| self.dml_color(f));
            if fill.is_none() { fill = Some(r("fillRef")); }
            if stroke.is_none() { stroke = Some(r("lnRef")); }
        }
        let fill = if is_line { None } else { fill.flatten() };
        (fill, stroke.flatten(), width)
    }

    /// Preset geometry drawn as SVG (lines, connectors, arrows, polygons...).
    fn dml_svg(&self, sp: Node, w: f32, h: f32) -> String {
        let sp_pr = child(sp, "spPr");
        let geom = sp_pr.and_then(|p| descendant(p, "prstGeom")).and_then(|p| attr(p, "prst")).unwrap_or("rect");
        let geom = if sp_pr.and_then(|p| child(p, "custGeom")).is_some() { "custom" } else { geom };
        let xfrm = sp_pr.and_then(|p| child(p, "xfrm"));
        let flip_h = xfrm.and_then(|x| attr(x, "flipH")).is_some_and(|v| v == "1" || v == "true");
        let flip_v = xfrm.and_then(|x| attr(x, "flipV")).is_some_and(|v| v == "1" || v == "true");
        let is_line = geom == "line" || geom.contains("Connector");
        let (fill, stroke, sw) = self.dml_paint(sp_pr, child(sp, "style"), is_line);
        if fill.is_none() && stroke.is_none() { return format!("<span class=\"shape\" style=\"width:{};height:{}\"></span>", pt(w), pt(h)); }
        let (x0, x1) = if flip_h { (w, 0.0) } else { (0.0, w) };
        let (y0, y1) = if flip_v { (h, 0.0) } else { (0.0, h) };
        let pts = |v: &[(f32, f32)]| v.iter().map(|(x, y)| format!("{},{}", num(*x), num(*y))).collect::<Vec<_>>().join(" ");
        let (hw, hh) = (w / 2.0, h / 2.0);
        let cust = sp_pr.and_then(|p| child(p, "custGeom"));
        let body = match geom {
            _ if cust.is_some() => cust_path(cust.expect("checked"), w, h, flip_h, flip_v),
            _ if is_line => {
                if geom.starts_with("bentConnector") {
                    format!("<polyline points=\"{}\"/>", pts(&[(x0, y0), ((x0 + x1) / 2.0, y0), ((x0 + x1) / 2.0, y1), (x1, y1)]))
                } else if geom.starts_with("curvedConnector") {
                    format!("<path d=\"M{} {} C{} {} {} {} {} {}\"/>", num(x0), num(y0), num((x0 + x1) / 2.0), num(y0), num((x0 + x1) / 2.0), num(y1), num(x1), num(y1))
                } else {
                    format!("<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>", num(x0), num(y0), num(x1), num(y1))
                }
            }
            "ellipse" | "flowChartConnector" => format!("<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"/>", num(hw), num(hh), num(hw), num(hh)),
            "roundRect" | "flowChartAlternateProcess" => { let r = w.min(h) * 0.1667; format!("<rect width=\"{}\" height=\"{}\" rx=\"{}\"/>", num(w), num(h), num(r)) }
            "triangle" | "flowChartExtract" => format!("<polygon points=\"{}\"/>", pts(&[(hw, 0.0), (w, h), (0.0, h)])),
            "rtTriangle" => format!("<polygon points=\"{}\"/>", pts(&[(0.0, 0.0), (w, h), (0.0, h)])),
            "diamond" | "flowChartDecision" => format!("<polygon points=\"{}\"/>", pts(&[(hw, 0.0), (w, hh), (hw, h), (0.0, hh)])),
            "parallelogram" | "flowChartInputOutput" => { let d = w.min(h) * 0.25; format!("<polygon points=\"{}\"/>", pts(&[(d, 0.0), (w, 0.0), (w - d, h), (0.0, h)])) }
            "trapezoid" => { let d = w.min(h) * 0.25; format!("<polygon points=\"{}\"/>", pts(&[(d, 0.0), (w - d, 0.0), (w, h), (0.0, h)])) }
            "hexagon" => { let d = w.min(h) * 0.25; format!("<polygon points=\"{}\"/>", pts(&[(d, 0.0), (w - d, 0.0), (w, hh), (w - d, h), (d, h), (0.0, hh)])) }
            "octagon" => { let d = w.min(h) * 0.29; format!("<polygon points=\"{}\"/>", pts(&[(d, 0.0), (w - d, 0.0), (w, d), (w, h - d), (w - d, h), (d, h), (0.0, h - d), (0.0, d)])) }
            "pentagon" => format!("<polygon points=\"{}\"/>", pts(&[(hw, 0.0), (w, h * 0.38), (w * 0.81, h), (w * 0.19, h), (0.0, h * 0.38)])),
            "homePlate" => { let d = w.min(h) * 0.5; format!("<polygon points=\"{}\"/>", pts(&[(0.0, 0.0), (w - d, 0.0), (w, hh), (w - d, h), (0.0, h)])) }
            "chevron" => { let d = w.min(h) * 0.5; format!("<polygon points=\"{}\"/>", pts(&[(0.0, 0.0), (w - d, 0.0), (w, hh), (w - d, h), (0.0, h), (d, hh)])) }
            "rightArrow" | "leftArrow" => {
                let d = w.min(h) * 0.5; let (t, b) = (h * 0.25, h * 0.75);
                let mut v = vec![(0.0, t), (w - d, t), (w - d, 0.0), (w, hh), (w - d, h), (w - d, b), (0.0, b)];
                if geom == "leftArrow" { for p in &mut v { p.0 = w - p.0; } }
                format!("<polygon points=\"{}\"/>", pts(&v))
            }
            "upArrow" | "downArrow" => {
                let d = w.min(h) * 0.5; let (l, r) = (w * 0.25, w * 0.75);
                let mut v = vec![(l, h), (l, d), (0.0, d), (hw, 0.0), (w, d), (r, d), (r, h)];
                if geom == "downArrow" { for p in &mut v { p.1 = h - p.1; } }
                format!("<polygon points=\"{}\"/>", pts(&v))
            }
            "star5" => {
                let mut v = vec![];
                for i in 0..10 { let a = std::f32::consts::PI * (i as f32) / 5.0 - std::f32::consts::FRAC_PI_2; let r = if i % 2 == 0 { 1.0 } else { 0.38 }; v.push((hw + hw * r * a.cos(), hh + hh * r * a.sin())); }
                format!("<polygon points=\"{}\"/>", pts(&v))
            }
            "flowChartTerminator" => format!("<rect width=\"{}\" height=\"{}\" rx=\"{}\"/>", num(w), num(h), num(hh)),
            "can" | "flowChartMagneticDisk" => { let ry = h * 0.1; format!("<path d=\"M0 {ry} A{hw} {ry} 0 0 1 {w} {ry} V{b} A{hw} {ry} 0 0 1 0 {b} Z M0 {ry} A{hw} {ry} 0 0 0 {w} {ry}\"/>", ry = num(ry), hw = num(hw), w = num(w), b = num(h - ry)) }
            _ => format!("<rect width=\"{}\" height=\"{}\"/>", num(w), num(h)),
        };
        // arrow heads on lines
        let ln = sp_pr.and_then(|p| child(p, "ln"));
        let has_head = |tag: &str| ln.and_then(|l| child(l, tag)).and_then(|e| attr(e, "type")).is_some_and(|t| t != "none");
        let col = stroke.clone().unwrap_or("none".into());
        let mut defs = String::new();
        let mut markers = String::new();
        static MARK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let mid = MARK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if is_line && (has_head("headEnd") || has_head("tailEnd")) {
            defs = format!("<defs><marker id=\"ah{mid}\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"4\" markerHeight=\"4\" orient=\"auto-start-reverse\"><path d=\"M0 0L10 5L0 10z\" fill=\"{col}\"/></marker></defs>");
            if has_head("headEnd") { let _ = write!(markers, " marker-start=\"url(#ah{mid})\""); }
            if has_head("tailEnd") { let _ = write!(markers, " marker-end=\"url(#ah{mid})\""); }
        }
        let body = body.replacen("/>", &format!("{markers}/>"), 1);
        format!(
            "<svg class=\"shape\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" preserveAspectRatio=\"none\" style=\"overflow:visible\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\">{defs}{body}</svg>",
            pt(w), pt(h), num(w.max(0.01)), num(h.max(0.01)), fill.unwrap_or("none".into()), col, num(sw)
        )
    }

    /// A wps shape: SVG geometry, with its text box (if any) on top.
    fn dml_wsp(&mut self, wsp: Node, w: f32, h: f32) -> String {
        let geom = child(wsp, "spPr").and_then(|p| descendant(p, "prstGeom")).and_then(|p| attr(p, "prst")).unwrap_or("rect");
        let geom = if child(wsp, "spPr").and_then(|p| child(p, "custGeom")).is_some() { "custom" } else { geom };
        let txbx = child(wsp, "txbx").or_else(|| descendant(wsp, "txbx"));
        match txbx {
            Some(tb) if geom == "rect" => {
                let box_css = self.shape_style(child(wsp, "spPr"), child(wsp, "style"));
                self.txbx_html(tb, child(wsp, "bodyPr"), w, Some(h), &box_css)
            }
            Some(tb) => {
                let svg = self.dml_svg(wsp, w, h);
                let text = self.txbx_html(tb, child(wsp, "bodyPr"), w, Some(h), "");
                format!("<span class=\"shpwrap\" style=\"width:{};height:{}\">{svg}{text}</span>", pt(w), pt(h))
            }
            None => self.dml_svg(wsp, w, h),
        }
    }

    fn shape_style(&self, sp_pr: Option<Node>, style: Option<Node>) -> String {
        let mut s = String::new();
        let color_of = |n: Node| -> Option<String> {
            if let Some(c) = child(n, "srgbClr").and_then(|c| attr(c, "val")) { return Some(format!("#{c}")); }
            if let Some(c) = child(n, "schemeClr").and_then(|c| attr(c, "val")) { return self.theme.scheme_color(c); }
            if let Some(c) = child(n, "sysClr").and_then(|c| attr(c, "lastClr")) { return Some(format!("#{c}")); }
            None
        };
        let mut fill_set = false;
        let mut line_set = false;
        if let Some(sp) = sp_pr {
            if let Some(f) = child(sp, "solidFill") { if let Some(c) = color_of(f) { let _ = write!(s, "background-color:{c};"); } fill_set = true; }
            if child(sp, "noFill").is_some() { fill_set = true; }
            if let Some(ln) = child(sp, "ln") {
                line_set = true;
                if child(ln, "noFill").is_none() {
                    let w = attr(ln, "w").and_then(emu).unwrap_or(0.75);
                    let c = child(ln, "solidFill").and_then(color_of).unwrap_or("#000".into());
                    let _ = write!(s, "border:{} solid {c};", pt(w));
                }
            }
        }
        if let Some(st) = style {
            if !fill_set { if let Some(c) = child(st, "fillRef").and_then(color_of) { if child(st, "fillRef").and_then(|f| attr(f, "idx")) != Some("0") { let _ = write!(s, "background-color:{c};"); } } }
            if !line_set { if let Some(c) = child(st, "lnRef").and_then(color_of) { if child(st, "lnRef").and_then(|f| attr(f, "idx")) != Some("0") { let _ = write!(s, "border:0.75pt solid {c};"); } } }
        }
        s
    }

    fn txbx_html(&mut self, txbx: Node, body_pr: Option<Node>, w: f32, h: Option<f32>, box_css: &str) -> String {
        let ins = |k: &str, d: f32| body_pr.and_then(|b| attr(b, k)).and_then(emu).unwrap_or(d);
        let (l, t, r, b) = (ins("lIns", 7.2), ins("tIns", 3.6), ins("rIns", 7.2), ins("bIns", 3.6));
        let anchor = body_pr.and_then(|b| attr(b, "anchor")).unwrap_or("t");
        let content = descendant(txbx, "txbxContent").unwrap_or(txbx);
        let mut blocks = vec![];
        flatten_blocks(content, &mut blocks);
        let saved = std::mem::take(&mut self.tbl_ctx);
        let inner = self.render_blocks(&blocks);
        self.tbl_ctx = saved;
        let jc = match anchor { "ctr" => "center", "b" => "flex-end", _ => "flex-start" };
        let auto = body_pr.is_some_and(|b| child(b, "spAutoFit").is_some());
        let hcss = match (h, auto) { (Some(h), false) => format!("height:{};", pt(h)), (Some(h), true) => format!("min-height:{};", pt(h)), _ => String::new() };
        let vert = body_pr.and_then(|b| attr(b, "vert")).is_some_and(|v| v.starts_with("eaVert") || v == "vert");
        let wm = if vert { "writing-mode:vertical-rl;" } else { "" };
        format!("<div class=\"txbx\" style=\"width:{};{hcss}padding:{} {} {} {};justify-content:{jc};{box_css}{wm}\">{inner}</div>",
            pt(w), pt(t), pt(r), pt(b), pt(l))
    }

    /// Returns (html, floating). Floating objects are emitted at the paragraph start.
    fn render_drawing(&mut self, d: Node) -> (String, bool) {
        let Some(holder) = d.children().find(|c| c.is_element() && matches!(name(*c), "inline" | "anchor")) else { return (String::new(), false) };
        let ext = child(holder, "extent");
        let w = ext.and_then(|e| attr(e, "cx")).and_then(emu).unwrap_or(0.0);
        let h = ext.and_then(|e| attr(e, "cy")).and_then(emu).unwrap_or(0.0);
        let gd = descendant(holder, "graphicData");
        let content = match gd {
            Some(g) if child(g, "wgp").or_else(|| child(g, "wpc")).is_some() =>
                self.render_group(child(g, "wgp").or_else(|| child(g, "wpc")).expect("checked"), w, h),
            Some(g) if child(g, "wsp").is_some() => self.dml_wsp(child(g, "wsp").expect("checked"), w, h),
            Some(g) if descendant(g, "txbx").is_some() => {
                let txbx = descendant(g, "txbx").expect("checked above");
                let wsp = txbx.ancestors().find(|a| a.is_element() && name(*a) == "wsp").unwrap_or(g);
                let box_css = self.shape_style(child(wsp, "spPr"), child(wsp, "style"));
                self.txbx_html(txbx, child(wsp, "bodyPr"), w, Some(h), &box_css)
            }
            Some(g) if descendant(g, "blip").is_some() && descendant(g, "wgp").is_none() => self.picture_html(g, w, h, ""),
            Some(g) if descendant(g, "chart").is_some() => format!("<span class=\"ph\" style=\"width:{};height:{}\">Chart</span>", pt(w), pt(h)),
            Some(g) if descendant(g, "blip").is_some() => {
                // Group: show its first picture scaled to the group extent.
                self.picture_html(g, w, h, "object-fit:contain;")
            }
            _ => format!("<span class=\"ph\" style=\"width:{};height:{}\"></span>", pt(w), pt(h)),
        };
        if name(holder) == "inline" {
            return (content, false);
        }
        // Floating object
        let dist = |k: &str| attr(holder, k).and_then(emu).unwrap_or(0.0);
        let behind = attr(holder, "behindDoc").is_some_and(|v| v == "1" || v == "true");
        let wrap = holder.children().find(|c| c.is_element() && name(*c).starts_with("wrap")).map(|c| name(c).to_string()).unwrap_or("wrapNone".into());
        let ph = child(holder, "positionH");
        let pv = child(holder, "positionV");
        let hrel = ph.and_then(|p| attr(p, "relativeFrom")).unwrap_or("column");
        let vrel = pv.and_then(|p| attr(p, "relativeFrom")).unwrap_or("paragraph");
        let hoff = ph.and_then(|p| child(p, "posOffset")).and_then(|o| o.text()).and_then(emu);
        let voff = pv.and_then(|p| child(p, "posOffset")).and_then(|o| o.text()).and_then(emu);
        let halign = ph.and_then(|p| child(p, "align")).and_then(|o| o.text());
        let valign = pv.and_then(|p| child(p, "align")).and_then(|o| o.text());
        let ext_attr = format!(
            " data-hrel=\"{hrel}\" data-vrel=\"{vrel}\" data-hoff=\"{}\" data-voff=\"{}\" data-ha=\"{}\" data-va=\"{}\" data-w=\"{}\" data-h=\"{}\"",
            hoff.map(num).unwrap_or_default(), voff.map(num).unwrap_or_default(), halign.unwrap_or(""), valign.unwrap_or(""), num(w), num(h)
        );
        let z = if behind { "z-index:-1;" } else { "z-index:2;" };
        if matches!(wrap.as_str(), "wrapSquare" | "wrapTight" | "wrapThrough") {
            let right = halign == Some("right") || (halign.is_none() && hoff.unwrap_or(0.0) > 200.0);
            let side = if right { "right" } else { "left" };
            let html = format!("<span class=\"flt\" style=\"float:{side};margin:{} {} {} {};width:{}\"{ext_attr} data-wrap=\"square\">{content}</span>",
                pt(dist("distT")), pt(dist("distR")), pt(dist("distB")), pt(dist("distL")), pt(w));
            return (html, true);
        }
        if wrap == "wrapTopAndBottom" {
            let html = format!("<span class=\"anc tb\" style=\"width:{};height:{};margin:{} 0 {} 0\"{ext_attr}>{content}</span>",
                pt(w), pt(h), pt(dist("distT")), pt(dist("distB")));
            return (html, true);
        }
        (format!("<span class=\"anc\" style=\"{z}width:{};height:{}\"{ext_attr}>{content}</span>", pt(w), pt(h)), true)
    }

    /// A DrawingML group (wpg:wgp / wpg:grpSp): children are placed in the
    /// group's child coordinate space, scaled to the group's extent.
    fn render_group(&mut self, grp: Node, w: f32, h: f32) -> String {
        let xfrm = child(grp, "grpSpPr").and_then(|g| child(g, "xfrm"));
        let pair = |n: &str, a: &str, b: &str| -> Option<(f64, f64)> {
            let e = xfrm.and_then(|x| child(x, n))?;
            Some((attr(e, a)?.parse().ok()?, attr(e, b)?.parse().ok()?))
        };
        let (chx, chy) = pair("chOff", "x", "y").or_else(|| pair("off", "x", "y")).unwrap_or((0.0, 0.0));
        let (chw, chh) = pair("chExt", "cx", "cy").or_else(|| pair("ext", "cx", "cy")).unwrap_or((w as f64 * 12700.0, h as f64 * 12700.0));
        let sx = if chw > 0.0 { w as f64 / chw } else { 1.0 / 12700.0 };
        let sy = if chh > 0.0 { h as f64 / chh } else { 1.0 / 12700.0 };
        let mut out = format!("<span class=\"grp\" style=\"width:{};height:{}\">", pt(w), pt(h));
        for c in grp.children().filter(|c| c.is_element()) {
            let kind = name(c);
            if !matches!(kind, "wsp" | "pic" | "grpSp" | "graphicFrame") { continue; }
            let pr = if kind == "grpSp" { child(c, "grpSpPr") } else { child(c, "spPr") };
            let cx = pr.and_then(|p| child(p, "xfrm"));
            let get = |n: &str, a: &str| -> f64 { cx.and_then(|x| child(x, n)).and_then(|e| attr(e, a)).and_then(|v| v.parse().ok()).unwrap_or(0.0) };
            let x = ((get("off", "x") - chx) * sx) as f32;
            let y = ((get("off", "y") - chy) * sy) as f32;
            let cw = (get("ext", "cx") * sx) as f32;
            let chh2 = (get("ext", "cy") * sy) as f32;
            let rot = cx.and_then(|x| attr(x, "rot")).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 60000.0;
            let inner = match kind {
                "grpSp" => self.render_group(c, cw, chh2),
                "pic" => self.picture_html(c, cw, chh2, ""),
                "graphicFrame" => format!("<span class=\"ph\" style=\"width:{};height:{}\"></span>", pt(cw), pt(chh2)),
                _ => self.dml_wsp(c, cw, chh2),
            };
            let rot_css = if rot.abs() > 0.01 { format!("transform:rotate({}deg);", num(rot)) } else { String::new() };
            let _ = write!(out, "<span class=\"gch\" style=\"left:{};top:{};width:{};height:{};{rot_css}\">{inner}</span>", pt(x), pt(y), pt(cw), pt(chh2));
        }
        out.push_str("</span>");
        out
    }

    /// Legacy VML pictures / text boxes / groups (w:pict, w:object).
    fn render_vml(&mut self, n: Node) -> (String, bool) {
        const SHAPES: [&str; 9] = ["group", "shape", "rect", "roundrect", "oval", "line", "polyline", "arc", "image"];
        let tops: Vec<Node> = n.children().filter(|c| c.is_element() && SHAPES.contains(&name(*c))).collect();
        let mut out = String::new();
        let mut floating = false;
        for shape in tops {
            let (h, f) = self.vml_top(shape);
            out.push_str(&h);
            floating |= f;
        }
        (out, floating)
    }

    fn vml_top(&mut self, shape: Node) -> (String, bool) {
        let map = vml_style(attr(shape, "style").unwrap_or(""));
        let len = |k: &str| map.get(k).and_then(|v| css_len(v));
        let w = len("width").unwrap_or(0.0);
        let h = len("height").unwrap_or(0.0);
        let content = if name(shape) == "group" { self.vml_group(shape, w, h) } else { self.vml_shape(shape, w, h) };
        if content.is_empty() { return (String::new(), false); }
        if map.get("position").map(|s| s.as_str()) != Some("absolute") {
            return (content, false);
        }
        let hrel = match map.get("mso-position-horizontal-relative").map(|s| s.as_str()) { Some("page") => "page", Some("margin") => "margin", _ => "column" };
        let vrel = match map.get("mso-position-vertical-relative").map(|s| s.as_str()) { Some("page") => "page", Some("margin") => "margin", _ => "paragraph" };
        let ha = map.get("mso-position-horizontal").cloned().unwrap_or_default();
        let va = map.get("mso-position-vertical").cloned().unwrap_or_default();
        let ha = if ha == "absolute" { String::new() } else { ha };
        let va = if va == "absolute" { String::new() } else { va };
        let z = if map.get("z-index").is_some_and(|z| z.starts_with('-')) { "z-index:-1;" } else { "z-index:2;" };
        let rot = map.get("rotation").and_then(|v| v.trim_end_matches("fd").parse::<f32>().ok()).filter(|r| r.abs() > 0.01)
            .map(|r| format!("transform:rotate({}deg);", num(r))).unwrap_or_default();
        let z = format!("{z}{rot}");
        (format!(
            "<span class=\"anc\" style=\"{z}width:{};height:{}\" data-hrel=\"{hrel}\" data-vrel=\"{vrel}\" data-hoff=\"{}\" data-voff=\"{}\" data-ha=\"{ha}\" data-va=\"{va}\" data-w=\"{}\" data-h=\"{}\">{content}</span>",
            pt(w), pt(h), num(len("margin-left").or(len("left")).unwrap_or(0.0)), num(len("margin-top").or(len("top")).unwrap_or(0.0)), num(w), num(h)
        ), true)
    }

    /// One VML shape: picture, text box, or a plain filled / stroked box.
    fn vml_shape(&mut self, shape: Node, w: f32, h: f32) -> String {
        // Attributes not set on the shape come from its <v:shapetype>.
        let stype = attr(shape, "type").map(|t| t.trim_start_matches('#').to_string()).and_then(|id| {
            shape.document().descendants().find(|d| d.is_element() && name(*d) == "shapetype" && attr(*d, "id") == Some(id.as_str()))
        });
        let va = |k: &str| attr(shape, k).or_else(|| stype.and_then(|t| attr(t, k)));
        let off = |k: &str, sub: &str| va(k).is_some_and(|f| f == "f" || f == "false")
            || child(shape, sub).and_then(|e| attr(e, "on")).is_some_and(|f| f == "f" || f == "false");
        let no_fill = off("filled", "fill");
        let no_stroke = off("stroked", "stroke");
        if let Some(tp) = child(shape, "textpath") {
            // WordArt / watermark text, stretched to the shape box by the viewer script.
            let text = attr(tp, "string").unwrap_or("");
            if text.is_empty() { return String::new(); }
            let font = vml_style(attr(tp, "style").unwrap_or("")).get("font-family").map(|f| f.trim_matches(|c| c == '"' || c == '\'').to_string());
            let color = attr(shape, "fillcolor").and_then(vml_color).unwrap_or("#000".into());
            let opacity = child(shape, "fill").and_then(|f| attr(f, "opacity")).and_then(|o| {
                let o = o.trim();
                if let Some(x) = o.strip_suffix('f') { x.parse::<f32>().ok().map(|v| v / 65536.0) } else { o.parse::<f32>().ok() }
            }).unwrap_or(1.0);
            return format!("<span class=\"wordart\" style=\"width:{};height:{};font-size:{};font-family:{};color:{color};opacity:{}\"><span>{}</span></span>",
                pt(w), pt(h), pt(h * 0.82), font_stack(font.as_deref(), None, false), num(opacity), esc(text));
        }
        let fill = if no_fill { String::new() } else {
            va("fillcolor").and_then(vml_color).map(|c| format!("background-color:{c};")).unwrap_or_else(|| "background-color:#fff;".into())
        };
        let stroke = if no_stroke { String::new() } else {
            let wt = va("strokeweight").and_then(css_len).unwrap_or(0.75);
            format!("border:{} solid {};", pt(wt), va("strokecolor").and_then(vml_color).unwrap_or("#000".into()))
        };
        if let Some(img) = child(shape, "imagedata") {
            let rid = attr(img, "id").or(attr(img, "relid")).unwrap_or("");
            return match self.image_src(rid) {
                Some((uri, true)) => format!("<img class=\"img\" src=\"{}\" style=\"width:{};height:{}\" alt=\"\">", esc(&uri), pt(w), pt(h)),
                Some((k, false)) => format!("<span class=\"ph\" style=\"width:{};height:{}\">{k}</span>", pt(w), pt(h)),
                None => String::new(),
            };
        }
        if let Some(tb) = child(shape, "textbox") {
            return self.txbx_html(tb, None, w, Some(h), &format!("{fill}{stroke}"));
        }
        if fill.is_empty() && stroke.is_empty() { return String::new(); }
        let radius = match name(shape) { "oval" => "border-radius:50%;", "roundrect" => "border-radius:12%;", _ => "" };
        if name(shape) == "line" {
            return format!("<span class=\"shape\" style=\"width:{};height:0;border:none;border-top:{}\"></span>", pt(w.max(1.0)), stroke.trim_start_matches("border:").trim_end_matches(';'));
        }
        format!("<span class=\"shape\" style=\"width:{};height:{};{fill}{stroke}{radius}\"></span>", pt(w), pt(h))
    }

    /// VML group: children use the group's coordinate system (coordsize / coordorigin).
    fn vml_group(&mut self, g: Node, w: f32, h: f32) -> String {
        let nums = |a: &str, d: (f32, f32)| -> (f32, f32) {
            attr(g, a).and_then(|v| { let mut it = v.split(',').map(|x| x.trim().parse::<f32>().ok()); Some((it.next()??, it.next()?.unwrap_or(d.1))) }).unwrap_or(d)
        };
        let (cw, ch) = nums("coordsize", (1000.0, 1000.0));
        let (ox, oy) = nums("coordorigin", (0.0, 0.0));
        let sx = if cw != 0.0 { w / cw } else { 0.0 };
        let sy = if ch != 0.0 { h / ch } else { 0.0 };
        let mut out = format!("<span class=\"grp\" style=\"width:{};height:{}\">", pt(w), pt(h));
        for c in g.children().filter(|c| c.is_element()) {
            if !matches!(name(c), "group" | "shape" | "rect" | "roundrect" | "oval" | "line" | "image") { continue; }
            let m = vml_style(attr(c, "style").unwrap_or(""));
            let raw = |k: &str| m.get(k).and_then(|v| v.trim_end_matches(|ch: char| ch.is_ascii_alphabetic()).trim().parse::<f32>().ok()).unwrap_or(0.0);
            let x = (raw("left") - ox) * sx;
            let y = (raw("top") - oy) * sy;
            let (iw, ih) = (raw("width") * sx, raw("height") * sy);
            let inner = if name(c) == "group" { self.vml_group(c, iw, ih) } else { self.vml_shape(c, iw, ih) };
            if inner.is_empty() { continue; }
            let rot = m.get("rotation").and_then(|v| v.parse::<f32>().ok()).filter(|r| r.abs() > 0.01).map(|r| format!("transform:rotate({}deg);", num(r))).unwrap_or_default();
            let _ = write!(out, "<span class=\"gch\" style=\"left:{};top:{};width:{};height:{};{rot}\">{inner}</span>", pt(x), pt(y), pt(iw), pt(ih));
        }
        out.push_str("</span>");
        out
    }
}

fn vml_style(style: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for kv in style.split(';') {
        if let Some((k, v)) = kv.split_once(':') { map.insert(k.trim().to_lowercase(), v.trim().to_string()); }
    }
    map
}

/// VML colours: "#ff0000", "red", "#f00 [3204]".
fn vml_color(v: &str) -> Option<String> {
    let c = v.split_whitespace().next()?;
    if c.starts_with('#') || c.chars().all(|ch| ch.is_ascii_alphabetic()) { Some(c.to_string()) } else { None }
}

enum LineMode {
    Auto(f32),
    Grid(f32, f32),
    Exact(f32),
    AtLeast(f32, Option<f32>),
}

impl LineMode {
    fn auto_mult(&self) -> Option<f32> {
        match self { LineMode::Auto(m) => Some(*m), _ => None }
    }
    fn css(&self, natural: f32, _r: &Renderer) -> String {
        match *self {
            LineMode::Auto(m) => format!("line-height:{};", num(m * 1.0)),
            LineMode::Exact(v) => format!("line-height:{};", pt(v)),
            LineMode::AtLeast(v, grid) => {
                let mut nat = natural;
                if let Some(p) = grid { nat = (nat / p - 0.05).ceil().max(1.0) * p; }
                format!("line-height:{};", pt(v.max(nat)))
            }
            LineMode::Grid(m, pitch) => {
                let n = (natural / pitch - 0.02).ceil().max(1.0);
                let h = if m <= 1.0 { n * pitch * m.max(0.5) } else { (n + m - 1.0) * pitch };
                format!("line-height:{};", pt(h))
            }
        }
    }
}

fn page_field(instr: &str) -> Option<&'static str> {
    let first = instr.split_whitespace().next().unwrap_or("");
    match first {
        "PAGE" => Some("fld-page"),
        "NUMPAGES" => Some("fld-pages"),
        "SECTIONPAGES" => Some("fld-secpages"),
        _ => None,
    }
}

fn field_format(instr: &str) -> &'static str {
    if instr.contains("ROMAN") { if instr.contains("\\* ROMAN") { "upperRoman" } else { "lowerRoman" } }
    else if instr.contains("ALPHABETIC") { if instr.contains("\\* ALPHABETIC") { "upperLetter" } else { "lowerLetter" } }
    else if instr.contains("ARABICDASH") { "dash" }
    else { "" }
}

fn outline_level(_ppr: &PPr, style: Option<&str>, styles: &Styles) -> Option<u32> {
    let s = style?;
    let _ = styles;
    let l = s.to_lowercase();
    l.strip_prefix("heading").and_then(|n| n.parse::<u32>().ok())
        .or_else(|| { let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect(); if s.starts_with('見') || l.starts_with('1') { d.parse().ok() } else { None } })
}

/// Paragraphs/tables in document order, looking through content controls etc.
pub fn flatten_blocks<'a, 'i>(n: Node<'a, 'i>, out: &mut Vec<Node<'a, 'i>>) {
    for c in n.children().filter(|c| c.is_element()) {
        match name(c) {
            "p" | "tbl" => out.push(c),
            "sdt" => if let Some(sc) = child(c, "sdtContent") { flatten_blocks(sc, out) },
            "customXml" | "ins" | "moveTo" | "sdtContent" => flatten_blocks(c, out),
            "AlternateContent" => if let Some(ch) = child(c, "Choice").or_else(|| child(c, "Fallback")) { flatten_blocks(ch, out) },
            _ => {}
        }
    }
}

fn flatten_tag<'a, 'i>(n: Node<'a, 'i>, tag: &str, out: &mut Vec<Node<'a, 'i>>) {
    for c in n.children().filter(|c| c.is_element()) {
        let nm = name(c);
        if nm == tag { out.push(c); }
        else if nm == "sdt" { if let Some(sc) = child(c, "sdtContent") { flatten_tag(sc, tag, out) } }
        else if nm == "customXml" || nm == "ins" { flatten_tag(c, tag, out) }
    }
}

fn css_len(v: &str) -> Option<f32> {
    let v = v.trim();
    let (n, unit) = v.find(|c: char| c.is_ascii_alphabetic()).map(|i| (&v[..i], &v[i..])).unwrap_or((v, "px"));
    let x: f32 = n.trim().parse().ok()?;
    Some(match unit {
        "pt" => x,
        "in" => x * 72.0,
        "cm" => x * 72.0 / 2.54,
        "mm" => x * 72.0 / 25.4,
        "px" => x * 0.75,
        "emu" => x / 12700.0,
        _ => x,
    })
}

/// Word's "single" line height as a multiple of the font size (ascent+descent+gap).
pub fn font_factor(font: &str) -> f32 {
    let l = font.to_lowercase();
    let has = |k: &str| l.contains(k);
    if has("yu gothic") || has("游ゴシック") || has("yu mincho") || has("游明朝") { 1.7 }
    else if has("meiryo") || has("メイリオ") { 1.5 }
    else if has("ms mincho") || has("ms gothic") || has("ms pmincho") || has("ms pgothic") || has("ｍｓ") || has("ms ui gothic")
        || has("hg") || has("biz ud") || has("ipa") { 1.0 }
    else if has("calibri") || has("verdana") { 1.22 }
    else if has("century gothic") { 1.23 }
    else if has("century") { 1.2 }
    else if has("cambria") { 1.17 }
    else if has("segoe") { 1.33 }
    else if has("tahoma") { 1.21 }
    else if has("courier") { 1.13 }
    else if has("georgia") { 1.14 }
    else if has("aptos") { 1.2 }
    else if has("times") || has("arial") || has("liberation") { 1.15 }
    else { 1.2 }
}

fn font_aliases(f: &str) -> &'static [&'static str] {
    let l = f.to_lowercase();
    let has = |k: &str| l.contains(k);
    if has("明朝") || has("mincho") {
        if has("游") || has("yu") { &["Yu Mincho", "YuMincho", "Hiragino Mincho ProN", "Noto Serif CJK JP", "Noto Serif JP", "IPAexMincho", "IPAMincho"] }
        else { &["MS Mincho", "ＭＳ 明朝", "Hiragino Mincho ProN", "IPAexMincho", "IPAMincho", "Noto Serif CJK JP", "Noto Serif JP"] }
    } else if has("ゴシック") || has("gothic") && !has("century") {
        if has("游") || has("yu") { &["Yu Gothic", "YuGothic", "Hiragino Sans", "Noto Sans CJK JP", "Noto Sans JP", "IPAexGothic"] }
        else { &["MS Gothic", "ＭＳ ゴシック", "Hiragino Sans", "IPAexGothic", "IPAGothic", "Noto Sans CJK JP", "Noto Sans JP"] }
    } else if has("メイリオ") || has("meiryo") { &["Meiryo", "Hiragino Sans", "Noto Sans CJK JP"] }
    else if has("calibri") { &["Carlito"] }
    else if has("cambria") { &["Caladea"] }
    else if has("times new roman") { &["Liberation Serif", "Tinos", "Times"] }
    else if has("arial") { &["Liberation Sans", "Arimo", "Helvetica"] }
    else if has("courier new") { &["Liberation Mono", "Cousine", "Courier"] }
    else if has("century gothic") { &["URW Gothic", "TeX Gyre Adventor"] }
    else if has("century") { &["Century Schoolbook", "TeX Gyre Schola", "C059"] }
    else if has("symbol") { &["Symbol"] }
    else { &[] }
}

fn is_serif(f: &str) -> bool {
    let l = f.to_lowercase();
    ["明朝", "mincho", "times", "century", "cambria", "georgia", "serif", "book", "garamond", "palatino", "教科書"]
        .iter().any(|k| l.contains(k)) && !l.contains("gothic") && !l.contains("sans")
}

pub fn font_stack(ascii: Option<&str>, ea: Option<&str>, ea_first: bool) -> String {
    let ascii = ascii.unwrap_or("Times New Roman");
    let mut names: Vec<String> = vec![];
    let add = |f: &str, names: &mut Vec<String>| {
        if f.is_empty() || names.iter().any(|n| n == f) { return; }
        names.push(f.to_string());
        for a in font_aliases(f) { if !names.iter().any(|n| n == a) { names.push(a.to_string()); } }
    };
    if ea_first { if let Some(e) = ea { add(e, &mut names); } }
    add(ascii, &mut names);
    if let Some(e) = ea { add(e, &mut names); }
    let generic = if is_serif(ea.unwrap_or(ascii)) { "serif" } else { "sans-serif" };
    let mut s: Vec<String> = names.iter().map(|n| format!("&quot;{}&quot;", n.replace('"', ""))).collect();
    s.push(generic.into());
    s.join(",")
}

/// DrawingML custom geometry (a:custGeom) as SVG paths in a w x h box.
fn cust_path(cust: Node, w: f32, h: f32, flip_h: bool, flip_v: bool) -> String {
    let mut out = String::new();
    let Some(list) = child(cust, "pathLst") else { return out };
    for path in list.children().filter(|c| c.is_element() && name(*c) == "path") {
        let pw: f32 = attr(path, "w").and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let ph: f32 = attr(path, "h").and_then(|v| v.parse().ok()).unwrap_or(0.0);
        // Coordinates are in path units when w/h are given, otherwise EMU.
        let kx = if pw > 0.0 { w / pw } else { 1.0 / 12700.0 };
        let ky = if ph > 0.0 { h / ph } else { 1.0 / 12700.0 };
        let fx = |x: f32| if flip_h { w - x * kx } else { x * kx };
        let fy = |y: f32| if flip_v { h - y * ky } else { y * ky };
        let pt_of = |p: Node| -> (f32, f32) {
            let g = |a: &str| attr(p, a).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            (fx(g("x")), fy(g("y")))
        };
        let mut d = String::new();
        let (mut cx, mut cy) = (0.0f32, 0.0f32);
        for seg in path.children().filter(|c| c.is_element()) {
            let pts: Vec<(f32, f32)> = seg.children().filter(|c| c.is_element() && name(*c) == "pt").map(pt_of).collect();
            match name(seg) {
                "moveTo" if !pts.is_empty() => { (cx, cy) = pts[0]; let _ = write!(d, "M{} {} ", num(cx), num(cy)); }
                "lnTo" if !pts.is_empty() => { (cx, cy) = pts[0]; let _ = write!(d, "L{} {} ", num(cx), num(cy)); }
                "cubicBezTo" if pts.len() >= 3 => {
                    let _ = write!(d, "C{} {} {} {} {} {} ", num(pts[0].0), num(pts[0].1), num(pts[1].0), num(pts[1].1), num(pts[2].0), num(pts[2].1));
                    (cx, cy) = pts[2];
                }
                "quadBezTo" if pts.len() >= 2 => {
                    let _ = write!(d, "Q{} {} {} {} ", num(pts[0].0), num(pts[0].1), num(pts[1].0), num(pts[1].1));
                    (cx, cy) = pts[1];
                }
                "arcTo" => {
                    let g = |a: &str| attr(seg, a).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
                    let (wr, hr) = (g("wR") * kx, g("hR") * ky);
                    let st = g("stAng") / 60000.0_f32;
                    let sw = g("swAng") / 60000.0_f32;
                    let (a0, a1) = (st.to_radians(), (st + sw).to_radians());
                    let (ox, oy) = (cx - wr * a0.cos(), cy - hr * a0.sin());
                    let (ex, ey) = (ox + wr * a1.cos(), oy + hr * a1.sin());
                    let large = if sw.abs() > 180.0 { 1 } else { 0 };
                    let mut sweep = if sw > 0.0 { 1 } else { 0 };
                    if flip_h != flip_v { sweep = 1 - sweep; }
                    let _ = write!(d, "A{} {} 0 {large} {sweep} {} {} ", num(wr), num(hr), num(ex), num(ey));
                    (cx, cy) = (ex, ey);
                }
                "close" => d.push_str("Z "),
                _ => {}
            }
        }
        let mut extra = String::new();
        if attr(path, "fill") == Some("none") { extra.push_str(" fill=\"none\""); }
        if attr(path, "stroke").is_some_and(|v| v == "0" || v == "false") { extra.push_str(" stroke=\"none\""); }
        let _ = write!(out, "<path d=\"{}\"{extra}/>", d.trim_end());
    }
    out
}
