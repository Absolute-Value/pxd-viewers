//! Run, paragraph, table and cell properties, with Word's override semantics:
//! every field is optional and `merge` lets a more specific level win.

use roxmltree::Node;

use crate::theme::Theme;
use crate::util::*;

macro_rules! merge_fields {
    ($self:ident, $o:ident; $($f:ident),*) => { $( if $o.$f.is_some() { $self.$f = $o.$f.clone(); } )* };
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Border {
    pub val: String,
    pub sz: f32, // points
    pub color: Option<String>,
    pub space: f32,
}

impl Border {
    pub fn parse(n: Node) -> Border {
        Border {
            val: attr(n, "val").unwrap_or("single").to_string(),
            sz: attr(n, "sz").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 8.0).unwrap_or(0.5),
            color: attr(n, "color").and_then(color),
            space: attr(n, "space").and_then(|v| v.parse().ok()).unwrap_or(0.0),
        }
    }
    pub fn is_none(&self) -> bool {
        matches!(self.val.as_str(), "nil" | "none" | "")
    }
    pub fn css(&self) -> String {
        if self.is_none() {
            return "none".into();
        }
        let (style, mul) = match self.val.as_str() {
            "double" | "triple" | "thinThickSmallGap" | "thickThinSmallGap" | "thinThickMediumGap"
            | "thickThinMediumGap" | "thinThickLargeGap" | "thickThinLargeGap" | "doubleWave" => ("double", 3.0),
            "dotted" => ("dotted", 1.0),
            "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash" => ("dashed", 1.0),
            "thick" => ("solid", 1.0),
            "outset" => ("outset", 1.0),
            "inset" => ("inset", 1.0),
            "threeDEmboss" => ("ridge", 1.0),
            "threeDEngrave" => ("groove", 1.0),
            _ => ("solid", 1.0),
        };
        let w = (self.sz * mul).max(0.25);
        format!("{} {} {}", pt(w), style, self.color.as_deref().unwrap_or("#000"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct RPr {
    pub style: Option<String>,
    pub b: Option<bool>,
    pub i: Option<bool>,
    pub caps: Option<bool>,
    pub small_caps: Option<bool>,
    pub strike: Option<bool>,
    pub dstrike: Option<bool>,
    pub vanish: Option<bool>,
    pub u: Option<String>,
    pub u_color: Option<String>,
    pub color: Option<String>,
    pub sz: Option<f32>,
    pub font_ascii: Option<String>,
    pub font_ea: Option<String>,
    pub hint: Option<String>,
    pub highlight: Option<String>,
    pub shd: Option<String>,
    pub vert_align: Option<String>,
    pub position: Option<f32>,
    pub spacing: Option<f32>,
    pub scale: Option<f32>,
    pub em: Option<String>,
    pub bdr: Option<Border>,
    pub outline: Option<bool>,
}

impl RPr {
    pub fn parse(n: Node, theme: &Theme) -> RPr {
        let mut r = RPr::default();
        for c in n.children().filter(|c| c.is_element()) {
            let v = attr(c, "val");
            match name(c) {
                "rStyle" => r.style = v.map(String::from),
                "b" => r.b = Some(on_off(c)),
                "i" => r.i = Some(on_off(c)),
                "caps" => r.caps = Some(on_off(c)),
                "smallCaps" => r.small_caps = Some(on_off(c)),
                "strike" => r.strike = Some(on_off(c)),
                "dstrike" => r.dstrike = Some(on_off(c)),
                "vanish" => r.vanish = Some(on_off(c)),
                "outline" => r.outline = Some(on_off(c)),
                "u" => {
                    r.u = Some(v.unwrap_or("single").to_string());
                    r.u_color = attr(c, "color").and_then(color);
                }
                "color" => r.color = Some(v.and_then(color).unwrap_or_default()),
                "sz" => r.sz = v.and_then(|v| v.parse::<f32>().ok()).map(|v| v / 2.0),
                "rFonts" => {
                    let pick = |th: &str, plain: &str| -> Option<String> {
                        if let Some(t) = attr(c, th) { if let Some(f) = theme.font(t) { return Some(f); } }
                        attr(c, plain).map(String::from)
                    };
                    if let Some(f) = pick("asciiTheme", "ascii").or_else(|| pick("hAnsiTheme", "hAnsi")) { r.font_ascii = Some(f); }
                    if let Some(f) = pick("eastAsiaTheme", "eastAsia") { r.font_ea = Some(f); }
                    if let Some(h) = attr(c, "hint") { r.hint = Some(h.into()); }
                }
                "highlight" => r.highlight = v.and_then(highlight_color).map(String::from).or(Some(String::new())),
                "shd" => r.shd = Some(attr(c, "fill").and_then(color).unwrap_or_default()),
                "vertAlign" => r.vert_align = v.map(String::from),
                "position" => r.position = v.and_then(|v| v.parse::<f32>().ok()).map(|v| v / 2.0),
                "spacing" => r.spacing = v.and_then(tw),
                "w" => r.scale = v.and_then(|v| v.trim_end_matches('%').parse::<f32>().ok()),
                "em" => r.em = v.map(String::from),
                "bdr" => r.bdr = Some(Border::parse(c)),
                _ => {}
            }
        }
        r
    }

    pub fn merge(&mut self, o: &RPr) {
        merge_fields!(self, o; style, b, i, caps, small_caps, strike, dstrike, vanish, u, u_color, color, sz,
            font_ascii, font_ea, hint, highlight, shd, vert_align, position, spacing, scale, em, bdr, outline);
    }

    pub fn size(&self) -> f32 {
        self.sz.unwrap_or(10.0)
    }
}

#[derive(Clone, Debug)]
pub struct Tab {
    pub pos: f32,
    pub kind: String,
    pub leader: String,
}

#[derive(Clone, Debug, Default)]
pub struct PPr {
    pub style: Option<String>,
    pub jc: Option<String>,
    pub ind_left: Option<f32>,
    pub ind_right: Option<f32>,
    /// positive = first line indent, negative = hanging
    pub ind_first: Option<f32>,
    pub ind_left_chars: Option<f32>,
    pub ind_right_chars: Option<f32>,
    pub ind_first_chars: Option<f32>,
    pub before: Option<f32>,
    pub after: Option<f32>,
    pub before_lines: Option<f32>,
    pub after_lines: Option<f32>,
    pub before_auto: Option<bool>,
    pub after_auto: Option<bool>,
    pub line: Option<f32>,
    pub line_rule: Option<String>,
    pub contextual: Option<bool>,
    pub keep_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub page_break_before: Option<bool>,
    pub widow: Option<bool>,
    pub snap_to_grid: Option<bool>,
    pub shd: Option<String>,
    pub bdr_top: Option<Border>,
    pub bdr_bottom: Option<Border>,
    pub bdr_left: Option<Border>,
    pub bdr_right: Option<Border>,
    pub num_id: Option<String>,
    pub ilvl: Option<u32>,
    pub tabs: Option<Vec<Tab>>,
    pub cleared_tabs: Option<Vec<f32>>,
    pub auto_space_de: Option<bool>,
    pub rtl: Option<bool>,
    pub frame: Option<bool>,
}

impl PPr {
    pub fn parse(n: Node) -> PPr {
        let mut p = PPr::default();
        for c in n.children().filter(|c| c.is_element()) {
            let v = attr(c, "val");
            match name(c) {
                "pStyle" => p.style = v.map(String::from),
                "jc" => p.jc = v.map(String::from),
                "ind" => {
                    if let Some(x) = attr(c, "left").or(attr(c, "start")).and_then(tw) { p.ind_left = Some(x); }
                    if let Some(x) = attr(c, "right").or(attr(c, "end")).and_then(tw) { p.ind_right = Some(x); }
                    if let Some(x) = attr(c, "firstLine").and_then(tw) { p.ind_first = Some(x); }
                    if let Some(x) = attr(c, "hanging").and_then(tw) { p.ind_first = Some(-x); }
                    let chars = |k: &str| attr(c, k).and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0);
                    if let Some(x) = chars("leftChars").or(chars("startChars")) { p.ind_left_chars = Some(x); }
                    if let Some(x) = chars("rightChars").or(chars("endChars")) { p.ind_right_chars = Some(x); }
                    if let Some(x) = chars("firstLineChars") { p.ind_first_chars = Some(x); }
                    if let Some(x) = chars("hangingChars") { p.ind_first_chars = Some(-x); }
                }
                "spacing" => {
                    if let Some(x) = attr(c, "before").and_then(tw) { p.before = Some(x); }
                    if let Some(x) = attr(c, "after").and_then(tw) { p.after = Some(x); }
                    let lines = |k: &str| attr(c, k).and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0);
                    if let Some(x) = lines("beforeLines") { p.before_lines = Some(x); }
                    if let Some(x) = lines("afterLines") { p.after_lines = Some(x); }
                    if let Some(x) = attr(c, "beforeAutospacing") { p.before_auto = Some(x == "1" || x == "true"); }
                    if let Some(x) = attr(c, "afterAutospacing") { p.after_auto = Some(x == "1" || x == "true"); }
                    if let Some(x) = attr(c, "line").and_then(|v| v.parse::<f32>().ok()) {
                        let rule = attr(c, "lineRule");
                        // A negative value is a fixed height: "exact", except that an
                        // explicit exact rule turns into "at least" (as Word does).
                        let rule = if x < 0.0 { if rule == Some("exact") { "atLeast" } else if rule == Some("atLeast") { "atLeast" } else { "exact" } } else { rule.unwrap_or("auto") };
                        p.line = Some(x.abs());
                        p.line_rule = Some(rule.to_string());
                    }
                }
                "contextualSpacing" => p.contextual = Some(on_off(c)),
                "keepNext" => p.keep_next = Some(on_off(c)),
                "keepLines" => p.keep_lines = Some(on_off(c)),
                "pageBreakBefore" => p.page_break_before = Some(on_off(c)),
                "widowControl" => p.widow = Some(on_off(c)),
                "snapToGrid" => p.snap_to_grid = Some(on_off(c)),
                "autoSpaceDE" => p.auto_space_de = Some(on_off(c)),
                "bidi" => p.rtl = Some(on_off(c)),
                "framePr" => p.frame = Some(true),
                "shd" => p.shd = Some(attr(c, "fill").and_then(color).unwrap_or_default()),
                "pBdr" => {
                    for b in c.children().filter(|b| b.is_element()) {
                        let bd = Some(Border::parse(b));
                        match name(b) {
                            "top" => p.bdr_top = bd,
                            "bottom" => p.bdr_bottom = bd,
                            "left" | "start" => p.bdr_left = bd,
                            "right" | "end" => p.bdr_right = bd,
                            _ => {}
                        }
                    }
                }
                "numPr" => {
                    if let Some(id) = child(c, "numId").and_then(|x| attr(x, "val")) { p.num_id = Some(id.into()); }
                    if let Some(l) = child(c, "ilvl").and_then(|x| attr(x, "val")).and_then(|v| v.parse().ok()) { p.ilvl = Some(l); }
                }
                "tabs" => {
                    let mut tabs = vec![];
                    let mut cleared = vec![];
                    for t in children(c, "tab") {
                        let pos = attr(t, "pos").and_then(tw).unwrap_or(0.0);
                        let kind = attr(t, "val").unwrap_or("left").to_string();
                        if kind == "clear" { cleared.push(pos); continue; }
                        tabs.push(Tab { pos, kind, leader: attr(t, "leader").unwrap_or("none").to_string() });
                    }
                    p.tabs = Some(tabs);
                    p.cleared_tabs = Some(cleared);
                }
                _ => {}
            }
        }
        p
    }

    pub fn merge(&mut self, o: &PPr) {
        // Tab stops accumulate down the style chain.
        if let Some(t) = &o.tabs {
            let mut all: Vec<Tab> = self.tabs.take().unwrap_or_default();
            if let Some(cl) = &o.cleared_tabs {
                all.retain(|x| !cl.iter().any(|c| (c - x.pos).abs() < 0.5));
            }
            all.retain(|x| !t.iter().any(|n| (n.pos - x.pos).abs() < 0.5));
            all.extend(t.iter().cloned());
            all.sort_by(|a, b| a.pos.total_cmp(&b.pos));
            self.tabs = Some(all);
        }
        // Explicit twip values replace char-based ones and vice versa.
        if o.ind_left.is_some() && o.ind_left_chars.is_none() { self.ind_left_chars = None; }
        if o.ind_right.is_some() && o.ind_right_chars.is_none() { self.ind_right_chars = None; }
        if o.ind_first.is_some() && o.ind_first_chars.is_none() { self.ind_first_chars = None; }
        if o.before.is_some() && o.before_lines.is_none() { self.before_lines = None; }
        if o.after.is_some() && o.after_lines.is_none() { self.after_lines = None; }
        merge_fields!(self, o; style, jc, ind_left, ind_right, ind_first, ind_left_chars, ind_right_chars, ind_first_chars,
            before, after, before_lines, after_lines, before_auto, after_auto, line, line_rule, contextual, keep_next,
            keep_lines, page_break_before, widow, snap_to_grid, shd, bdr_top, bdr_bottom, bdr_left, bdr_right,
            num_id, ilvl, auto_space_de, rtl, frame);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Borders {
    pub top: Option<Border>,
    pub left: Option<Border>,
    pub bottom: Option<Border>,
    pub right: Option<Border>,
    pub inside_h: Option<Border>,
    pub inside_v: Option<Border>,
}

impl Borders {
    pub fn parse(n: Node) -> Borders {
        let mut b = Borders::default();
        for c in n.children().filter(|c| c.is_element()) {
            let bd = Some(Border::parse(c));
            match name(c) {
                "top" => b.top = bd,
                "left" | "start" => b.left = bd,
                "bottom" => b.bottom = bd,
                "right" | "end" => b.right = bd,
                "insideH" => b.inside_h = bd,
                "insideV" => b.inside_v = bd,
                _ => {}
            }
        }
        b
    }
    pub fn merge(&mut self, o: &Borders) {
        merge_fields!(self, o; top, left, bottom, right, inside_h, inside_v);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Margins {
    pub top: Option<f32>,
    pub left: Option<f32>,
    pub bottom: Option<f32>,
    pub right: Option<f32>,
}

impl Margins {
    pub fn parse(n: Node) -> Margins {
        let mut m = Margins::default();
        for c in n.children().filter(|c| c.is_element()) {
            let v = attr(c, "w").and_then(tw).map(|v| v.max(0.0)); // Word ignores negative cell margins
            match name(c) {
                "top" => m.top = v,
                "left" | "start" => m.left = v,
                "bottom" => m.bottom = v,
                "right" | "end" => m.right = v,
                _ => {}
            }
        }
        m
    }
    pub fn merge(&mut self, o: &Margins) {
        merge_fields!(self, o; top, left, bottom, right);
    }
}

#[derive(Clone, Debug, Default)]
pub struct TblPr {
    pub style: Option<String>,
    pub width: Option<(f32, String)>,
    pub jc: Option<String>,
    pub ind: Option<f32>,
    pub borders: Borders,
    pub cell_mar: Margins,
    pub shd: Option<String>,
    pub look: Option<u32>,
    pub layout_fixed: Option<bool>,
    pub floating: Option<bool>,
}

fn parse_width(c: Node) -> Option<(f32, String)> {
    let kind = attr(c, "type").unwrap_or("dxa").to_string();
    let w = attr(c, "w")?;
    let v = if kind == "pct" {
        if let Some(p) = w.strip_suffix('%') { p.parse::<f32>().ok()? } else { w.parse::<f32>().ok()? / 50.0 }
    } else {
        w.parse::<f32>().ok()? / 20.0
    };
    Some((v, kind))
}

impl TblPr {
    pub fn parse(n: Node) -> TblPr {
        let mut t = TblPr::default();
        for c in n.children().filter(|c| c.is_element()) {
            match name(c) {
                "tblStyle" => t.style = attr(c, "val").map(String::from),
                "tblW" => t.width = parse_width(c),
                "jc" => t.jc = attr(c, "val").map(String::from),
                "tblInd" => t.ind = attr(c, "w").and_then(tw),
                "tblBorders" => t.borders = Borders::parse(c),
                "tblCellMar" => t.cell_mar = Margins::parse(c),
                "shd" => t.shd = Some(attr(c, "fill").and_then(color).unwrap_or_default()),
                "tblLayout" => t.layout_fixed = Some(attr(c, "type") == Some("fixed")),
                "tblpPr" => t.floating = Some(true),
                "tblLook" => {
                    let mut v = attr(c, "val").and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(0);
                    let flag = |k: &str| attr(c, k).map(|x| x == "1" || x == "true");
                    for (k, bit) in [("firstRow", 0x20), ("lastRow", 0x40), ("firstColumn", 0x80), ("lastColumn", 0x100), ("noHBand", 0x200), ("noVBand", 0x400)] {
                        match flag(k) { Some(true) => v |= bit, Some(false) => v &= !bit, None => {} }
                    }
                    t.look = Some(v);
                }
                _ => {}
            }
        }
        t
    }
    pub fn merge(&mut self, o: &TblPr) {
        merge_fields!(self, o; style, width, jc, ind, shd, look, layout_fixed, floating);
        self.borders.merge(&o.borders);
        self.cell_mar.merge(&o.cell_mar);
    }
}

#[derive(Clone, Debug, Default)]
pub struct TcPr {
    pub width: Option<(f32, String)>,
    pub span: Option<usize>,
    pub vmerge: Option<String>,
    pub hmerge: Option<String>,
    pub borders: Borders,
    pub shd: Option<String>,
    pub valign: Option<String>,
    pub mar: Margins,
    pub no_wrap: Option<bool>,
    pub vertical_text: Option<String>,
}

impl TcPr {
    pub fn parse(n: Node) -> TcPr {
        let mut t = TcPr::default();
        for c in n.children().filter(|c| c.is_element()) {
            match name(c) {
                "tcW" => t.width = parse_width(c),
                "gridSpan" => t.span = attr(c, "val").and_then(|v| v.parse().ok()),
                "vMerge" => t.vmerge = Some(attr(c, "val").unwrap_or("continue").to_string()),
                "hMerge" => t.hmerge = Some(attr(c, "val").unwrap_or("continue").to_string()),
                "tcBorders" => t.borders = Borders::parse(c),
                "shd" => t.shd = Some(attr(c, "fill").and_then(color).unwrap_or_default()),
                "vAlign" => t.valign = attr(c, "val").map(String::from),
                "tcMar" => t.mar = Margins::parse(c),
                "noWrap" => t.no_wrap = Some(on_off(c)),
                "textDirection" => t.vertical_text = attr(c, "val").map(String::from),
                _ => {}
            }
        }
        t
    }
    pub fn merge(&mut self, o: &TcPr) {
        merge_fields!(self, o; width, span, vmerge, hmerge, shd, valign, no_wrap, vertical_text);
        self.borders.merge(&o.borders);
        self.mar.merge(&o.mar);
    }
}
