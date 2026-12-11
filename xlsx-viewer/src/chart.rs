//! DrawingML charts: model, parsing (from chartN.xml) and rendering.

use crate::xml::Node;
use eframe::egui::{
    self, epaint::TextShape, Color32, FontFamily, FontId, Galley, Mesh, Painter, Pos2, Rect,
    Shape, Stroke, Vec2,
};
use std::sync::Arc;

// ============================================================== model

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Paint {
    #[default]
    Auto,
    None,
    Solid(Color32),
}

#[derive(Clone, Debug, Default)]
pub struct ShapeStyle {
    pub fill: Paint,
    pub line: Paint,
    pub line_w: Option<f32>, // points
    pub dash: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TextStyle {
    pub size: Option<f32>, // points
    pub color: Option<Color32>,
    pub bold: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct DLbls {
    pub show_val: bool,
    pub show_pct: bool,
    pub show_cat: bool,
    pub show_ser: bool,
    pub pos: String,
    pub num_fmt: Option<String>,
    pub text: TextStyle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bar { horizontal: bool },
    Line,
    Area,
    Pie,
    Doughnut { hole: f32 },
    Scatter,
    Radar,
}

#[derive(Clone, Debug, Default)]
pub struct Marker {
    pub symbol: Option<String>, // None = auto
    pub size: Option<f32>,
    pub style: ShapeStyle,
}

#[derive(Clone, Debug, Default)]
pub struct Series {
    pub idx: u32,
    pub name: String,
    pub name_ref: Option<String>,
    pub cats: Vec<String>,
    pub cat_nums: Vec<Option<f64>>,
    pub cat_fmt: Option<String>,
    pub cat_ref: Option<String>,
    pub vals: Vec<Option<f64>>,
    pub val_ref: Option<String>,
    pub xvals: Vec<Option<f64>>,
    pub x_ref: Option<String>,
    pub fmt: Option<String>,
    pub style: ShapeStyle,
    pub marker: Option<Marker>,
    pub points: Vec<(u32, ShapeStyle)>,
    pub dlbls: Option<DLbls>,
    pub smooth: bool,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub kind: Kind,
    pub grouping: String,
    pub vary_colors: bool,
    pub gap: f32,
    pub overlap: f32,
    pub series: Vec<Series>,
    pub ax_ids: Vec<u32>,
    pub marker: bool,
    pub first_slice: f32,
    pub scatter_style: String,
    pub dlbls: Option<DLbls>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AxKind {
    Cat,
    Val,
    Date,
    Ser,
}

#[derive(Clone, Debug)]
pub struct Axis {
    pub id: u32,
    pub kind: AxKind,
    pub pos: String,
    pub deleted: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major: Option<f64>,
    pub reverse: bool,
    pub gridlines: Option<ShapeStyle>,
    pub num_fmt: Option<String>,
    pub source_linked: bool,
    pub cross_between: String,
    pub title: Option<String>,
    pub title_style: TextStyle,
    pub text: TextStyle,
    pub line: ShapeStyle,
    pub no_labels: bool,
    pub cross_ax: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Chart {
    pub title: Option<String>,
    pub title_auto: bool,
    pub title_style: TextStyle,
    pub legend: Option<(String, TextStyle)>,
    pub groups: Vec<Group>,
    pub axes: Vec<Axis>,
    pub plot_layout: Option<[f32; 4]>,
    pub area: ShapeStyle,
    pub plot: ShapeStyle,
    pub text: TextStyle,
    pub rounded: bool,
}

#[derive(Clone, Debug)]
pub enum Anchor {
    /// (col, col offset emu, row, row offset emu) from/to
    TwoCell((u32, f64, u32, f64), (u32, f64, u32, f64)),
    OneCell((u32, f64, u32, f64), (f64, f64)),
    Absolute((f64, f64), (f64, f64)),
}

#[derive(Clone, Debug)]
pub struct ChartObj {
    pub z: usize,
    pub anchor: Anchor,
    pub chart: Chart,
}

// ============================================================== parsing

pub type ThemeColors = Vec<(u8, u8, u8)>;

fn scheme(theme: &ThemeColors, name: &str) -> Option<(u8, u8, u8)> {
    let i = match name {
        "dk1" | "tx1" => 0,
        "lt1" | "bg1" => 1,
        "dk2" | "tx2" => 2,
        "lt2" | "bg2" => 3,
        "accent1" => 4,
        "accent2" => 5,
        "accent3" => 6,
        "accent4" => 7,
        "accent5" => 8,
        "accent6" => 9,
        "hlink" => 10,
        "folHlink" => 11,
        _ => return None,
    };
    theme.get(i).copied()
}

fn preset(name: &str) -> (u8, u8, u8) {
    match name {
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "gray" | "grey" => (128, 128, 128),
        _ => (0, 0, 0),
    }
}

pub fn lum(c: (u8, u8, u8), lum_mod: f64, lum_off: f64) -> (u8, u8, u8) {
    let (h, l, s) = crate::xlsx::rgb_to_hls(c.0, c.1, c.2);
    crate::xlsx::hls_to_rgb(h, (l * lum_mod + lum_off).clamp(0.0, 1.0), s)
}

/// Parse a color choice element (srgbClr, schemeClr, ...) found among `n`'s children.
pub fn color_of(n: &Node, theme: &ThemeColors) -> Option<Color32> {
    for c in &n.children {
        let base = match c.name.as_str() {
            "srgbClr" => {
                let v = u32::from_str_radix(c.val()?, 16).ok()?;
                ((v >> 16) as u8, (v >> 8) as u8, v as u8)
            }
            "schemeClr" => scheme(theme, c.val()?)?,
            "sysClr" => {
                let v = c.attr("lastClr").and_then(|v| u32::from_str_radix(v, 16).ok());
                match v {
                    Some(v) => ((v >> 16) as u8, (v >> 8) as u8, v as u8),
                    None if c.val() == Some("window") => (255, 255, 255),
                    None => (0, 0, 0),
                }
            }
            "prstClr" => preset(c.val().unwrap_or("")),
            "scrgbClr" => {
                let f = |k: &str| (c.attr(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / 100000.0 * 255.0) as u8;
                (f("r"), f("g"), f("b"))
            }
            _ => continue,
        };
        let mut rgb = base;
        let mut lm = 1.0;
        let mut lo = 0.0;
        let mut alpha = 255u8;
        for m in &c.children {
            let v = m.val().and_then(|v| v.parse::<f64>().ok()).unwrap_or(100000.0) / 100000.0;
            match m.name.as_str() {
                "lumMod" => lm = v,
                "lumOff" => lo = v,
                "shade" => {
                    rgb = ((rgb.0 as f64 * v) as u8, (rgb.1 as f64 * v) as u8, (rgb.2 as f64 * v) as u8)
                }
                "tint" => {
                    let t = |x: u8| (x as f64 + (255.0 - x as f64) * (1.0 - v)) as u8;
                    rgb = (t(rgb.0), t(rgb.1), t(rgb.2))
                }
                "alpha" => alpha = (v * 255.0).round() as u8,
                _ => {}
            }
        }
        if lm != 1.0 || lo != 0.0 {
            rgb = lum(rgb, lm, lo);
        }
        return Some(Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha));
    }
    None
}

fn paint_of(n: &Node, theme: &ThemeColors) -> Paint {
    if n.child("noFill").is_some() {
        return Paint::None;
    }
    if let Some(sf) = n.child("solidFill") {
        return color_of(sf, theme).map(Paint::Solid).unwrap_or(Paint::Auto);
    }
    if let Some(gf) = n.child("gradFill") {
        // use the first gradient stop
        if let Some(gs) = gf.get("gsLst/gs") {
            return color_of(gs, theme).map(Paint::Solid).unwrap_or(Paint::Auto);
        }
    }
    if let Some(pf) = n.child("pattFill") {
        if let Some(fg) = pf.child("fgClr") {
            return color_of(fg, theme).map(Paint::Solid).unwrap_or(Paint::Auto);
        }
    }
    Paint::Auto
}

fn sp_pr(parent: &Node, theme: &ThemeColors) -> ShapeStyle {
    let Some(sp) = parent.child("spPr") else { return ShapeStyle::default() };
    let mut st = ShapeStyle { fill: paint_of(sp, theme), ..Default::default() };
    if let Some(ln) = sp.child("ln") {
        st.line = paint_of(ln, theme);
        st.line_w = ln.attr("w").and_then(|w| w.parse::<f32>().ok()).map(|w| w / 12700.0);
        st.dash = ln.child("prstDash").and_then(|d| d.val()).map(|v| v != "solid").unwrap_or(false);
    }
    st
}

fn text_style(n: Option<&Node>, theme: &ThemeColors) -> TextStyle {
    let mut ts = TextStyle::default();
    let Some(n) = n else { return ts };
    // txPr/p/pPr/defRPr or rich/p/r/rPr
    let mut rprs = Vec::new();
    n.find_all("defRPr", &mut rprs);
    n.find_all("rPr", &mut rprs);
    for r in rprs {
        if ts.size.is_none() {
            ts.size = r.attr("sz").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0);
        }
        if ts.bold.is_none() {
            ts.bold = r.attr("b").map(|v| v == "1" || v == "true");
        }
        if ts.color.is_none() {
            if let Some(sf) = r.child("solidFill") {
                ts.color = color_of(sf, theme);
            }
        }
    }
    ts
}

fn rich_text(n: &Node) -> Option<String> {
    let rich = n.find("rich")?;
    let mut lines = Vec::new();
    for p in rich.children("p") {
        let mut ts = Vec::new();
        p.find_all("t", &mut ts);
        lines.push(ts.iter().map(|t| t.text.as_str()).collect::<String>());
    }
    let s = lines.join("\n");
    if s.trim().is_empty() { None } else { Some(s) }
}

/// Values from strRef/numRef/strLit/numLit (cache) -> (strings, numbers, formatCode, ref formula)
fn data_source(n: &Node) -> (Vec<String>, Vec<Option<f64>>, Option<String>, Option<String>) {
    let src = n
        .children
        .iter()
        .find(|c| matches!(c.name.as_str(), "strRef" | "numRef" | "strLit" | "numLit" | "multiLvlStrRef"));
    let Some(src) = src else { return (vec![], vec![], None, None) };
    let formula = src.child("f").map(|f| f.text.trim().to_string()).filter(|s| !s.is_empty());
    let cache = match src.name.as_str() {
        "strRef" => src.child("strCache"),
        "numRef" => src.child("numCache"),
        "multiLvlStrRef" => src.child("multiLvlStrCache").and_then(|c| c.child("lvl")),
        _ => Some(src),
    };
    let mut strs = Vec::new();
    let mut nums = Vec::new();
    let mut fmt = None;
    if let Some(c) = cache {
        let count = c.cval_f("ptCount").unwrap_or(0.0) as usize;
        fmt = c.child("formatCode").map(|f| f.text.clone());
        let pts: Vec<(usize, String)> = c
            .children("pt")
            .map(|p| {
                let idx = p.attr("idx").and_then(|i| i.parse().ok()).unwrap_or(0);
                (idx, p.child("v").map(|v| v.text.clone()).unwrap_or_default())
            })
            .collect();
        let n = count.max(pts.iter().map(|p| p.0 + 1).max().unwrap_or(0));
        strs = vec![String::new(); n];
        nums = vec![None; n];
        for (i, v) in pts {
            nums[i] = v.trim().parse().ok();
            strs[i] = v;
        }
    }
    (strs, nums, fmt, formula)
}

fn dlbls(n: Option<&Node>, theme: &ThemeColors) -> Option<DLbls> {
    let n = n?;
    if n.cbool("delete") == Some(true) {
        return None;
    }
    let d = DLbls {
        show_val: n.cbool("showVal").unwrap_or(false),
        show_pct: n.cbool("showPercent").unwrap_or(false),
        show_cat: n.cbool("showCatName").unwrap_or(false),
        show_ser: n.cbool("showSerName").unwrap_or(false),
        pos: n.cval("dLblPos").unwrap_or("").to_string(),
        num_fmt: n.child("numFmt").and_then(|f| f.attr("formatCode")).map(|s| s.to_string()),
        text: text_style(n.child("txPr"), theme),
    };
    if d.show_val || d.show_pct || d.show_cat || d.show_ser { Some(d) } else { None }
}

pub fn parse_chart(xml: &str, theme: &ThemeColors) -> Option<Chart> {
    let doc = Node::parse(xml);
    let cs = doc.child("chartSpace")?;
    let ch = cs.child("chart")?;
    let mut c = Chart {
        area: sp_pr(cs, theme),
        text: text_style(cs.child("txPr"), theme),
        rounded: cs.cval("roundedCorners") == Some("1"),
        ..Default::default()
    };
    let auto_deleted = ch.cbool("autoTitleDeleted").unwrap_or(false);
    if let Some(t) = ch.child("title") {
        c.title = t.child("tx").and_then(rich_text);
        c.title_auto = c.title.is_none();
        c.title_style = text_style(t.child("tx").or(t.child("txPr")), theme);
        if c.title_style.size.is_none() {
            c.title_style = TextStyle { ..text_style(t.child("txPr"), theme) };
        }
    }
    let _ = auto_deleted;
    if let Some(l) = ch.child("legend") {
        let pos = l.cval("legendPos").unwrap_or("r").to_string();
        c.legend = Some((pos, text_style(l.child("txPr"), theme)));
    }
    let pa = ch.child("plotArea")?;
    c.plot = sp_pr(pa, theme);
    if let Some(ml) = pa.get("layout/manualLayout") {
        let g = |k: &str| ml.cval_f(k).map(|v| v as f32);
        if let (Some(x), Some(y), Some(w), Some(h)) = (g("x"), g("y"), g("w"), g("h")) {
            c.plot_layout = Some([x, y, w, h]);
        }
    }
    for g in &pa.children {
        let kind = match g.name.as_str() {
            "barChart" | "bar3DChart" => Kind::Bar { horizontal: g.cval("barDir") == Some("bar") },
            "lineChart" | "line3DChart" | "stockChart" => Kind::Line,
            "areaChart" | "area3DChart" => Kind::Area,
            "pieChart" | "pie3DChart" | "ofPieChart" => Kind::Pie,
            "doughnutChart" => Kind::Doughnut { hole: g.cval_f("holeSize").unwrap_or(50.0) as f32 },
            "scatterChart" | "bubbleChart" => Kind::Scatter,
            "radarChart" => Kind::Radar,
            _ => continue,
        };
        let stacked_default = matches!(kind, Kind::Bar { .. });
        let grouping = g.cval("grouping").unwrap_or(if stacked_default { "clustered" } else { "standard" }).to_string();
        let mut grp = Group {
            kind: kind.clone(),
            grouping: grouping.clone(),
            vary_colors: g.cval("varyColors").map(|v| v == "1" || v == "true").unwrap_or(false),
            gap: g.cval_f("gapWidth").unwrap_or(150.0) as f32,
            overlap: g
                .cval_f("overlap")
                .unwrap_or(if grouping.contains("tacked") { 100.0 } else { 0.0 }) as f32,
            series: vec![],
            ax_ids: g.children("axId").filter_map(|a| a.val()?.parse().ok()).collect(),
            marker: g.cbool("marker").unwrap_or(true),
            first_slice: g.cval_f("firstSliceAng").unwrap_or(0.0) as f32,
            scatter_style: g.cval("scatterStyle").unwrap_or("lineMarker").to_string(),
            dlbls: dlbls(g.child("dLbls"), theme),
        };
        for s in g.children("ser") {
            let mut ser = Series {
                idx: s.cval_f("idx").unwrap_or(grp.series.len() as f64) as u32,
                style: sp_pr(s, theme),
                smooth: s.cval("smooth") == Some("1"),
                dlbls: dlbls(s.child("dLbls"), theme),
                ..Default::default()
            };
            if let Some(tx) = s.child("tx") {
                if let Some(v) = tx.child("v") {
                    ser.name = v.text.clone();
                } else {
                    let (strs, _, _, f) = data_source(tx);
                    ser.name = strs.join(" ");
                    ser.name_ref = f;
                }
            }
            let cat = s.child("cat").or(s.child("xVal"));
            if let Some(cat) = cat {
                let (strs, nums, fmt, f) = data_source(cat);
                if s.child("xVal").is_some() {
                    ser.xvals = nums.clone();
                    ser.x_ref = f.clone();
                }
                ser.cats = strs;
                ser.cat_nums = nums;
                ser.cat_fmt = fmt;
                ser.cat_ref = f;
            }
            if let Some(v) = s.child("val").or(s.child("yVal")) {
                let (_, nums, fmt, f) = data_source(v);
                ser.vals = nums;
                ser.fmt = fmt;
                ser.val_ref = f;
            }
            if let Some(m) = s.child("marker") {
                ser.marker = Some(Marker {
                    symbol: m.cval("symbol").map(|s| s.to_string()),
                    size: m.cval_f("size").map(|v| v as f32),
                    style: sp_pr(m, theme),
                });
            }
            for d in s.children("dPt") {
                if let Some(i) = d.cval_f("idx") {
                    ser.points.push((i as u32, sp_pr(d, theme)));
                }
            }
            grp.series.push(ser);
        }
        c.groups.push(grp);
    }
    for a in &pa.children {
        let kind = match a.name.as_str() {
            "catAx" => AxKind::Cat,
            "valAx" => AxKind::Val,
            "dateAx" => AxKind::Date,
            "serAx" => AxKind::Ser,
            _ => continue,
        };
        let sc = a.child("scaling");
        let nf = a.child("numFmt");
        c.axes.push(Axis {
            id: a.cval_f("axId").unwrap_or(0.0) as u32,
            kind,
            pos: a.cval("axPos").unwrap_or("b").to_string(),
            deleted: a.cbool("delete").unwrap_or(false),
            min: sc.and_then(|s| s.cval_f("min")),
            max: sc.and_then(|s| s.cval_f("max")),
            major: a.cval_f("majorUnit"),
            reverse: sc.and_then(|s| s.cval("orientation")) == Some("maxMin"),
            gridlines: a.child("majorGridlines").map(|g| sp_pr(g, theme)),
            num_fmt: nf.and_then(|f| f.attr("formatCode")).map(|s| s.to_string()),
            source_linked: nf.and_then(|f| f.attr("sourceLinked")).map(|v| v == "1").unwrap_or(true),
            cross_between: a.cval("crossBetween").unwrap_or("").to_string(),
            title: a.child("title").and_then(|t| t.child("tx")).and_then(rich_text),
            title_style: text_style(a.child("title").and_then(|t| t.child("tx")), theme),
            text: text_style(a.child("txPr"), theme),
            line: sp_pr(a, theme),
            no_labels: a.cval("tickLblPos") == Some("none"),
            cross_ax: a.cval_f("crossAx").unwrap_or(0.0) as u32,
        });
    }
    if c.title_auto {
        // automatic title: the series name when there is exactly one series
        let all: Vec<&Series> = c.groups.iter().flat_map(|g| g.series.iter()).collect();
        if all.len() == 1 && !all[0].name.is_empty() {
            c.title = Some(all[0].name.clone());
        }
    }
    Some(c)
}

fn emu_pt(n: &Node) -> (u32, f64, u32, f64) {
    let g = |k: &str| n.child(k).map(|c| c.text.trim().parse::<f64>().unwrap_or(0.0)).unwrap_or(0.0);
    (g("col") as u32, g("colOff"), g("row") as u32, g("rowOff"))
}

/// A picture placed on a sheet.
#[derive(Clone, Debug)]
pub struct PicRef {
    pub embed: String,
    /// crop fractions (left, top, right, bottom)
    pub crop: [f32; 4],
    pub rot: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// sub-rectangle of the anchor box (for pictures inside groups)
    pub frac: [f32; 4],
}

#[derive(Default)]
pub struct DrawingItems {
    pub shapes: Vec<crate::shape::ShapeObj>,
    /// (z-order, anchor, chart relationship id)
    pub charts: Vec<(usize, Anchor, String)>,
    pub pics: Vec<(usize, Anchor, PicRef)>,
    /// shapes / text boxes that are not rendered
    pub other: bool,
}

/// Parse a drawing part.
pub fn parse_drawing(xml: &str, theme: &ThemeColors) -> DrawingItems {
    let doc = Node::parse(xml);
    let mut out = DrawingItems::default();
    let Some(root) = doc.child("wsDr") else { return out };
    for a in &root.children {
        let anchor = match a.name.as_str() {
            "twoCellAnchor" => match (a.child("from"), a.child("to")) {
                (Some(f), Some(t)) => Anchor::TwoCell(emu_pt(f), emu_pt(t)),
                _ => continue,
            },
            "oneCellAnchor" => {
                let (Some(f), Some(e)) = (a.child("from"), a.child("ext")) else { continue };
                let g = |k: &str| e.attr(k).and_then(|v| v.parse().ok()).unwrap_or(0.0);
                Anchor::OneCell(emu_pt(f), (g("cx"), g("cy")))
            }
            "absoluteAnchor" => {
                let (Some(p), Some(e)) = (a.child("pos"), a.child("ext")) else { continue };
                let g = |n: &Node, k: &str| n.attr(k).and_then(|v| v.parse().ok()).unwrap_or(0.0);
                Anchor::Absolute((g(p, "x"), g(p, "y")), (g(e, "cx"), g(e, "cy")))
            }
            _ => continue,
        };
        let z = out.charts.len() + out.pics.len() + out.shapes.len();
        let mut charts = Vec::new();
        a.find_all("chart", &mut charts);
        if let Some(id) = charts.iter().find_map(|c| c.attr("id")) {
            out.charts.push((z, anchor, id.to_string()));
            continue;
        }
        let Some(el) = a
            .children
            .iter()
            .find(|c| !matches!(c.name.as_str(), "from" | "to" | "ext" | "pos" | "clientData"))
        else {
            continue;
        };
        let col = crate::shape::collect(el, theme);
        if col.unsupported {
            out.other = true;
        }
        if !col.leaves.is_empty() {
            out.shapes.push(crate::shape::ShapeObj { z, anchor: anchor.clone(), leaves: col.leaves });
        }
        for pr in col.pics {
            out.pics.push((z, anchor.clone(), pr));
        }
    }
    out
}

// ============================================================== rendering

const TEXT: Color32 = Color32::from_rgb(0x59, 0x59, 0x59);
const GRID: Color32 = Color32::from_rgb(0xD9, 0xD9, 0xD9);

pub struct Env<'a> {
    pub z: f32,
    pub family: FontFamily,
    pub date1904: bool,
    pub theme: &'a ThemeColors,
}

/// Default series color (Office 2013+ style): accents, then lighter/darker variants.
pub fn auto_color(theme: &ThemeColors, i: u32) -> Color32 {
    let acc = theme.get(4 + (i % 6) as usize).copied().unwrap_or((0x44, 0x72, 0xC4));
    let rgb = match (i / 6) % 6 {
        0 => acc,
        1 => lum(acc, 0.6, 0.0),
        2 => lum(acc, 0.8, 0.2),
        3 => lum(acc, 0.8, 0.0),
        4 => lum(acc, 0.6, 0.4),
        _ => lum(acc, 0.5, 0.0),
    };
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

fn solid(p: Paint, auto: Color32) -> Option<Color32> {
    match p {
        Paint::Auto => Some(auto),
        Paint::None => None,
        Paint::Solid(c) => Some(c),
    }
}

struct Txt<'a> {
    p: &'a Painter,
    env: &'a Env<'a>,
}

impl Txt<'_> {
    fn galley(&self, s: &str, ts: &TextStyle, def_size: f32, def_bold: bool) -> Arc<Galley> {
        let size = ts.size.unwrap_or(def_size) * 96.0 / 72.0 * self.env.z;
        let color = ts.color.unwrap_or(TEXT);
        let _ = def_bold;
        self.p.layout_no_wrap(s.to_string(), FontId::new(size.max(1.0), self.env.family.clone()), color)
    }
    fn draw(&self, g: &Arc<Galley>, pos: Pos2, bold: bool) {
        self.p.galley(pos, g.clone(), TEXT);
        if bold {
            self.p.galley(pos + Vec2::new(0.6 * self.env.z.max(0.7), 0.0), g.clone(), TEXT);
        }
    }
    fn draw_rot(&self, g: &Arc<Galley>, pos: Pos2, angle: f32) {
        self.p.add(TextShape::new(pos, g.clone(), TEXT).with_angle(angle));
    }
}

fn nice_step(range: f64, target: f64) -> f64 {
    if range <= 0.0 || !range.is_finite() {
        return 1.0;
    }
    let raw = range / target.max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let r = raw / mag;
    let n = if r <= 1.0 {
        1.0
    } else if r <= 2.0 {
        2.0
    } else if r <= 5.0 {
        5.0
    } else {
        10.0
    };
    n * mag
}

/// Excel-like automatic axis scale.
fn axis_scale(mut lo: f64, mut hi: f64, ax: Option<&Axis>, len_px: f32, z: f32, percent: bool) -> (f64, f64, f64) {
    if percent {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    if !lo.is_finite() || !hi.is_finite() {
        lo = 0.0;
        hi = 1.0;
    }
    if lo == hi {
        if hi == 0.0 {
            hi = 1.0
        } else if hi > 0.0 {
            lo = 0.0
        } else {
            hi = 0.0
        }
    }
    // include zero unless the data is far from it
    if lo > 0.0 && (hi - lo) / hi > 1.0 / 6.0 {
        lo = 0.0;
    }
    if hi < 0.0 && (lo - hi) / lo > 1.0 / 6.0 {
        hi = 0.0;
    }
    let fixed_min = ax.and_then(|a| a.min);
    let fixed_max = ax.and_then(|a| a.max);
    let lo = fixed_min.unwrap_or(lo);
    let hi = fixed_max.unwrap_or(hi);
    let target = (len_px / (36.0 * z.max(0.3))).clamp(2.0, 10.0) as f64;
    let step = ax.and_then(|a| a.major).unwrap_or_else(|| nice_step((hi - lo) * 1.05, target));
    let mut mn = fixed_min.unwrap_or_else(|| if lo >= 0.0 { 0.0f64.max((lo / step).floor() * step) } else { (lo / step).floor() * step });
    let mut mx = fixed_max.unwrap_or_else(|| {
        let m = (hi / step).ceil() * step;
        if hi > 0.0 && (m - hi) < (hi - lo) * 0.05 { m + step } else { m }
    });
    if percent {
        mn = mn.max(-1.0);
        mx = mx.min(1.0);
    }
    if mx <= mn {
        mx = mn + step;
    }
    (mn, mx, step)
}

fn fmt_num(v: f64, fmt: Option<&str>, env: &Env) -> String {
    let code = fmt.filter(|f| !f.is_empty()).unwrap_or("General");
    let v = if v.abs() < 1e-12 { 0.0 } else { v };
    crate::numfmt::format_number(v, code, env.date1904).plain_text().trim().to_string()
}

fn mesh_poly(p: &Painter, pts: &[Pos2], color: Color32) {
    // fan triangulation (valid for convex and star-shaped polygons from pts[0])
    if pts.len() < 3 {
        return;
    }
    let mut m = Mesh::default();
    for q in pts {
        m.colored_vertex(*q, color);
    }
    for i in 1..pts.len() as u32 - 1 {
        m.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(m));
}

fn draw_marker(p: &Painter, at: Pos2, sym: &str, size: f32, fill: Option<Color32>, line: Option<Color32>) {
    let r = size / 2.0;
    let stroke = line.map(|c| Stroke::new(1.0, c)).unwrap_or(Stroke::NONE);
    match sym {
        "none" => {}
        "square" => {
            let rc = Rect::from_center_size(at, Vec2::splat(size));
            if let Some(f) = fill {
                p.rect_filled(rc, 0.0, f);
            }
            p.rect_stroke(rc, 0.0, stroke, egui::StrokeKind::Middle);
        }
        "diamond" | "triangle" => {
            let pts: Vec<Pos2> = if sym == "diamond" {
                vec![at + Vec2::new(0.0, -r), at + Vec2::new(r, 0.0), at + Vec2::new(0.0, r), at + Vec2::new(-r, 0.0)]
            } else {
                vec![at + Vec2::new(0.0, -r), at + Vec2::new(r, r), at + Vec2::new(-r, r)]
            };
            p.add(Shape::convex_polygon(pts, fill.unwrap_or(Color32::TRANSPARENT), stroke));
        }
        "x" | "plus" | "star" | "dash" => {
            let c = line.or(fill).unwrap_or(Color32::BLACK);
            let s = Stroke::new(1.5, c);
            if sym != "plus" && sym != "dash" {
                p.line_segment([at + Vec2::new(-r, -r), at + Vec2::new(r, r)], s);
                p.line_segment([at + Vec2::new(-r, r), at + Vec2::new(r, -r)], s);
            }
            if sym != "x" {
                p.line_segment([at + Vec2::new(-r, 0.0), at + Vec2::new(r, 0.0)], s);
            }
            if sym == "plus" || sym == "star" {
                p.line_segment([at + Vec2::new(0.0, -r), at + Vec2::new(0.0, r)], s);
            }
        }
        _ => {
            p.circle(at, r, fill.unwrap_or(Color32::TRANSPARENT), stroke);
        }
    }
}

fn polyline(p: &Painter, pts: &[Pos2], stroke: Stroke, smooth: bool, dash: bool) {
    if pts.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = if smooth && pts.len() > 2 {
        let mut out = Vec::new();
        for i in 0..pts.len() - 1 {
            let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
            let (p1, p2) = (pts[i], pts[i + 1]);
            let p3 = if i + 2 < pts.len() { pts[i + 2] } else { p2 };
            for k in 0..12 {
                let t = k as f32 / 12.0;
                let t2 = t * t;
                let t3 = t2 * t;
                let f = |a: f32, b: f32, c: f32, d: f32| {
                    0.5 * ((2.0 * b) + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3)
                };
                out.push(Pos2::new(f(p0.x, p1.x, p2.x, p3.x), f(p0.y, p1.y, p2.y, p3.y)));
            }
        }
        out.push(*pts.last().unwrap());
        out
    } else {
        pts.to_vec()
    };
    if dash {
        for s in Shape::dashed_line(&pts, stroke, stroke.width * 3.0, stroke.width * 2.0) {
            p.add(s);
        }
    } else {
        p.add(Shape::line(pts, stroke));
    }
}

struct LegendItem {
    name: String,
    color: Color32,
    line: bool,
    marker: Option<String>,
}

pub fn draw(p: &Painter, rect: Rect, c: &Chart, env: &Env) {
    let z = env.z;
    let p = &p.with_clip_rect(p.clip_rect().intersect(rect.expand(1.0)));
    let tx = Txt { p, env };
    let base_size = c.text.size.unwrap_or(9.0);

    // ---- chart area
    if let Some(f) = solid(c.area.fill, Color32::WHITE) {
        p.rect_filled(rect, if c.rounded { 8.0 * z } else { 0.0 }, f);
    }
    if let Some(l) = solid(c.area.line, GRID) {
        let w = c.area.line_w.map(|w| (w * 4.0 / 3.0 * z).max(1.0)).unwrap_or(1.0);
        p.rect_stroke(rect.shrink(0.5), if c.rounded { 8.0 * z } else { 0.0 }, Stroke::new(w, l), egui::StrokeKind::Middle);
    }
    let pad = 9.0 * z;
    let mut inner = rect.shrink(pad);
    if inner.width() < 10.0 || inner.height() < 10.0 {
        return;
    }

    // ---- title
    if let Some(t) = &c.title {
        let g = tx.galley(t, &c.title_style, 14.0f32.max(base_size), false);
        let pos = Pos2::new(inner.center().x - g.size().x / 2.0, inner.top());
        tx.draw(&g, pos, c.title_style.bold.unwrap_or(false));
        inner.min.y += g.size().y + 6.0 * z;
    }

    let pie_group = c.groups.iter().find(|g| matches!(g.kind, Kind::Pie | Kind::Doughnut { .. }));

    // ---- legend
    if let Some((pos, lts)) = &c.legend {
        let mut items = Vec::new();
        if let Some(g) = pie_group {
            if let Some(s) = g.series.first() {
                for (i, name) in categories(s).iter().enumerate() {
                    items.push(LegendItem {
                        name: name.clone(),
                        color: point_color(g, s, i as u32, env),
                        line: false,
                        marker: None,
                    });
                }
            }
        } else {
            for g in &c.groups {
                for s in &g.series {
                    let is_line = matches!(g.kind, Kind::Line | Kind::Radar)
                        || (g.kind == Kind::Scatter && s.style.line != Paint::None && g.scatter_style != "marker");
                    let color = if is_line {
                        solid(s.style.line, auto_color(env.theme, s.idx)).unwrap_or(auto_color(env.theme, s.idx))
                    } else {
                        solid(s.style.fill, auto_color(env.theme, s.idx)).unwrap_or(Color32::TRANSPARENT)
                    };
                    let marker = if matches!(g.kind, Kind::Line | Kind::Scatter | Kind::Radar) {
                        marker_symbol(g, s)
                    } else {
                        None
                    };
                    let name = if s.name.is_empty() { format!("系列{}", s.idx + 1) } else { s.name.clone() };
                    items.push(LegendItem { name, color, line: is_line, marker });
                }
            }
        }
        let galleys: Vec<Arc<Galley>> = items.iter().map(|it| tx.galley(&it.name, lts, base_size, false)).collect();
        let sw = 18.0 * z; // swatch area
        let gap = 10.0 * z;
        let item_w = |g: &Arc<Galley>| sw + 4.0 * z + g.size().x;
        let row_h = galleys.iter().map(|g| g.size().y).fold(12.0 * z, f32::max);
        let draw_item = |it: &LegendItem, g: &Arc<Galley>, at: Pos2| {
            let cy = at.y + row_h / 2.0;
            if it.line {
                p.line_segment([Pos2::new(at.x, cy), Pos2::new(at.x + sw, cy)], Stroke::new(2.0 * z.max(0.5), it.color));
            } else {
                let s = 7.0 * z;
                p.rect_filled(Rect::from_center_size(Pos2::new(at.x + sw / 2.0, cy), Vec2::splat(s)), 0.0, it.color);
            }
            if let Some(m) = &it.marker {
                draw_marker(p, Pos2::new(at.x + sw / 2.0, cy), m, 6.0 * z, Some(it.color), Some(it.color));
            }
            p.galley(Pos2::new(at.x + sw + 4.0 * z, cy - g.size().y / 2.0), g.clone(), TEXT);
        };
        match pos.as_str() {
            "b" | "t" => {
                // wrap into rows
                let mut rows: Vec<Vec<usize>> = vec![vec![]];
                let mut w = 0.0;
                for (i, g) in galleys.iter().enumerate() {
                    let iw = item_w(g) + gap;
                    if w + iw > inner.width() && !rows.last().unwrap().is_empty() {
                        rows.push(vec![]);
                        w = 0.0;
                    }
                    rows.last_mut().unwrap().push(i);
                    w += iw;
                }
                let total_h = rows.len() as f32 * row_h;
                let mut y = if pos == "b" { inner.bottom() - total_h } else { inner.top() };
                for row in &rows {
                    let rw: f32 = row.iter().map(|&i| item_w(&galleys[i]) + gap).sum::<f32>() - gap;
                    let mut x = inner.center().x - rw / 2.0;
                    for &i in row {
                        draw_item(&items[i], &galleys[i], Pos2::new(x, y));
                        x += item_w(&galleys[i]) + gap;
                    }
                    y += row_h;
                }
                if pos == "b" {
                    inner.max.y -= total_h + 6.0 * z;
                } else {
                    inner.min.y += total_h + 6.0 * z;
                }
            }
            _ => {
                let w = galleys.iter().map(item_w).fold(0.0, f32::max);
                let total_h = galleys.len() as f32 * (row_h + 2.0 * z);
                let x = if pos == "l" { inner.left() } else { inner.right() - w };
                let mut y = if pos == "tr" { inner.top() } else { inner.center().y - total_h / 2.0 };
                for (it, g) in items.iter().zip(&galleys) {
                    draw_item(it, g, Pos2::new(x, y));
                    y += row_h + 2.0 * z;
                }
                if pos == "l" {
                    inner.min.x += w + 8.0 * z;
                } else {
                    inner.max.x -= w + 8.0 * z;
                }
            }
        }
    }

    if inner.width() < 4.0 || inner.height() < 4.0 {
        return;
    }
    let manual = c.plot_layout.map(|[x, y, w, h]| {
        Rect::from_min_size(
            Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height()),
            Vec2::new(w * rect.width(), h * rect.height()),
        )
    });

    if let Some(g) = pie_group {
        draw_pie(p, &tx, manual.unwrap_or(inner), g, env, base_size);
        return;
    }
    draw_cartesian(p, &tx, inner, manual, c, env, base_size);
}

fn categories(s: &Series) -> Vec<String> {
    let n = s.vals.len().max(s.cats.len());
    (0..n)
        .map(|i| match (s.cats.get(i), s.cat_nums.get(i).copied().flatten()) {
            (_, Some(v)) if s.cat_fmt.as_deref().map(|f| f != "General").unwrap_or(false) => {
                crate::numfmt::format_number(v, s.cat_fmt.as_deref().unwrap(), false).plain_text()
            }
            (Some(c), _) if !c.is_empty() => c.clone(),
            _ => (i + 1).to_string(),
        })
        .collect()
}

fn point_color(g: &Group, s: &Series, i: u32, env: &Env) -> Color32 {
    if let Some((_, st)) = s.points.iter().find(|(k, _)| *k == i) {
        if let Paint::Solid(c) = st.fill {
            return c;
        }
    }
    if g.vary_colors {
        auto_color(env.theme, i)
    } else {
        solid(s.style.fill, auto_color(env.theme, s.idx)).unwrap_or(auto_color(env.theme, s.idx))
    }
}

fn marker_symbol(g: &Group, s: &Series) -> Option<String> {
    if g.kind == Kind::Scatter && (g.scatter_style == "line" || g.scatter_style == "smooth") {
        return None;
    }
    match s.marker.as_ref().and_then(|m| m.symbol.clone()) {
        Some(sym) if sym == "none" => None,
        Some(sym) if sym == "auto" => Some("circle".into()),
        Some(sym) => Some(sym),
        None => {
            if g.marker || g.kind == Kind::Scatter {
                Some("circle".into())
            } else {
                None
            }
        }
    }
}

fn draw_pie(p: &Painter, tx: &Txt, area: Rect, g: &Group, env: &Env, base_size: f32) {
    let z = env.z;
    let center = area.center();
    let r_out = (area.width().min(area.height()) / 2.0 - 2.0 * z).max(2.0);
    let (series, hole) = match g.kind {
        Kind::Doughnut { hole } => (g.series.iter().collect::<Vec<_>>(), hole / 100.0),
        _ => (g.series.iter().take(1).collect(), 0.0),
    };
    let ring_w = (r_out - r_out * hole) / series.len().max(1) as f32;
    for (si, s) in series.iter().enumerate() {
        let total: f64 = s.vals.iter().flatten().map(|v| v.abs()).sum();
        if total <= 0.0 {
            continue;
        }
        let r1 = r_out - ring_w * si as f32;
        let r0 = r1 - ring_w;
        let r0 = if hole == 0.0 && series.len() == 1 { 0.0 } else { r0.max(0.0) };
        let mut ang = g.first_slice.to_radians() - std::f32::consts::FRAC_PI_2;
        let border = solid(s.style.line, Color32::WHITE);
        let mut edges = Vec::new();
        let dl = s.dlbls.as_ref().or(g.dlbls.as_ref());
        for (i, v) in s.vals.iter().enumerate() {
            let Some(v) = v else { continue };
            let frac = (v.abs() / total) as f32;
            let sweep = frac * std::f32::consts::TAU;
            let color = point_color(g, s, i as u32, env);
            let steps = ((sweep / 0.05).ceil() as usize).max(2);
            let mut m = Mesh::default();
            let at = |a: f32, r: f32| center + Vec2::new(a.cos(), a.sin()) * r;
            for k in 0..=steps {
                let a = ang + sweep * k as f32 / steps as f32;
                m.colored_vertex(at(a, r0), color);
                m.colored_vertex(at(a, r1), color);
            }
            for k in 0..steps as u32 {
                let b = k * 2;
                m.add_triangle(b, b + 1, b + 2);
                m.add_triangle(b + 1, b + 3, b + 2);
            }
            p.add(Shape::mesh(m));
            edges.push(ang);
            if let Some(d) = dl {
                let mid = ang + sweep / 2.0;
                let mut parts = Vec::new();
                if d.show_cat {
                    parts.push(categories(s).get(i).cloned().unwrap_or_default());
                }
                if d.show_val {
                    parts.push(fmt_num(*v, d.num_fmt.as_deref().or(s.fmt.as_deref()), env));
                }
                if d.show_pct {
                    parts.push(fmt_num(frac as f64, Some(d.num_fmt.as_deref().unwrap_or("0%")), env));
                }
                let text = parts.join("\n");
                let gl = tx.galley(&text, &d.text, base_size, false);
                let rr = if d.pos == "outEnd" { r1 + 6.0 * z + gl.size().x.max(gl.size().y) / 2.0 } else { r0 + (r1 - r0) * 0.62 };
                let c = at(mid, rr);
                tx.draw(&gl, c - gl.size() / 2.0, false);
            }
            ang += sweep;
        }
        if let Some(b) = border {
            let st = Stroke::new((1.5 * z).max(0.75), b);
            for a in edges {
                let d = Vec2::new(a.cos(), a.sin());
                p.line_segment([center + d * r0, center + d * r1], st);
            }
            if r0 > 0.0 {
                p.circle_stroke(center, r0, st);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cartesian(p: &Painter, tx: &Txt, inner: Rect, manual: Option<Rect>, c: &Chart, env: &Env, base_size: f32) {
    let z = env.z;
    let horizontal = c.groups.iter().any(|g| matches!(g.kind, Kind::Bar { horizontal: true }));
    let is_scatter = c.groups.iter().all(|g| g.kind == Kind::Scatter) && !c.groups.is_empty();
    let ax = |id: u32| c.axes.iter().find(|a| a.id == id);

    // category info
    let first = c.groups.iter().flat_map(|g| g.series.iter()).next();
    let ncat = c.groups.iter().flat_map(|g| g.series.iter()).map(|s| s.vals.len().max(s.cats.len())).max().unwrap_or(0);
    let cat_labels: Vec<String> = first.map(categories).unwrap_or_default();

    // value axis for each group: the Val axis among its ids (for scatter: the y axis)
    let val_axis_of = |g: &Group| -> Option<&Axis> {
        let axes: Vec<&Axis> = g.ax_ids.iter().filter_map(|i| ax(*i)).collect();
        if g.kind == Kind::Scatter {
            axes.iter().find(|a| a.pos == "l" || a.pos == "r").copied().or(axes.get(1).copied())
        } else {
            axes.iter().find(|a| a.kind == AxKind::Val).copied()
        }
    };
    let cat_axis_of = |g: &Group| -> Option<&Axis> {
        let axes: Vec<&Axis> = g.ax_ids.iter().filter_map(|i| ax(*i)).collect();
        if g.kind == Kind::Scatter {
            axes.iter().find(|a| a.pos == "b" || a.pos == "t").copied().or(axes.first().copied())
        } else {
            axes.iter().find(|a| a.kind != AxKind::Val).copied()
        }
    };

    // ranges per value axis id
    struct VRange {
        id: u32,
        lo: f64,
        hi: f64,
        percent: bool,
        secondary: bool,
        fmt: Option<String>,
    }
    let mut ranges: Vec<VRange> = Vec::new();
    for g in &c.groups {
        let va = val_axis_of(g);
        let id = va.map(|a| a.id).unwrap_or(0);
        let percent = g.grouping == "percentStacked";
        let stacked = g.grouping == "stacked" || percent;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        if stacked {
            for i in 0..ncat {
                let (mut pos, mut neg, mut tot) = (0.0, 0.0, 0.0);
                for s in &g.series {
                    let v = s.vals.get(i).copied().flatten().unwrap_or(0.0);
                    if v >= 0.0 { pos += v } else { neg += v }
                    tot += v.abs();
                }
                if percent && tot > 0.0 {
                    pos /= tot;
                    neg /= tot;
                }
                lo = lo.min(neg);
                hi = hi.max(pos);
            }
        } else {
            for s in &g.series {
                for v in s.vals.iter().flatten() {
                    lo = lo.min(*v);
                    hi = hi.max(*v);
                }
            }
        }
        let secondary = va.map(|a| a.pos == "r" || (horizontal && a.pos == "t")).unwrap_or(false)
            && ranges.iter().any(|r| r.id != id);
        let fmt = va.and_then(|a| if a.source_linked { None } else { a.num_fmt.clone() })
            .or_else(|| if percent { Some("0%".into()) } else { g.series.first().and_then(|s| s.fmt.clone()) })
            .or_else(|| va.and_then(|a| a.num_fmt.clone()));
        if let Some(r) = ranges.iter_mut().find(|r| r.id == id) {
            r.lo = r.lo.min(lo);
            r.hi = r.hi.max(hi);
        } else {
            ranges.push(VRange { id, lo, hi, percent, secondary, fmt });
        }
    }
    // scatter x range
    let mut xr = (f64::INFINITY, f64::NEG_INFINITY);
    if is_scatter {
        for s in c.groups.iter().flat_map(|g| g.series.iter()) {
            for (i, _) in s.vals.iter().enumerate() {
                let x = s.xvals.get(i).copied().flatten().unwrap_or((i + 1) as f64);
                xr.0 = xr.0.min(x);
                xr.1 = xr.1.max(x);
            }
        }
    }
    let x_axis = c.groups.first().and_then(|g| cat_axis_of(g));
    let x_fmt = x_axis
        .and_then(|a| if a.source_linked { None } else { a.num_fmt.clone() })
        .or_else(|| first.and_then(|s| s.cat_fmt.clone()));

    // ---- measure labels to size the plot area
    let primary = ranges.iter().find(|r| !r.secondary);
    let secondary = ranges.iter().find(|r| r.secondary);
    let label_ts = |a: Option<&Axis>| a.map(|a| a.text.clone()).unwrap_or_default();
    let val_len_guess = if horizontal { inner.width() } else { inner.height() };
    let scales: Vec<(u32, (f64, f64, f64))> = ranges
        .iter()
        .map(|r| (r.id, axis_scale(r.lo, r.hi, ax(r.id), val_len_guess * 0.8, z, r.percent)))
        .collect();
    let scale_of = |id: u32| scales.iter().find(|s| s.0 == id).map(|s| s.1).unwrap_or((0.0, 1.0, 0.2));
    let tick_labels = |r: &VRange| -> Vec<(f64, String)> {
        let (mn, mx, st) = scale_of(r.id);
        let mut v = mn;
        let mut out = Vec::new();
        let mut guard = 0;
        while v <= mx + st * 1e-6 && guard < 200 {
            out.push((v, fmt_num(v, r.fmt.as_deref(), env)));
            v += st;
            guard += 1;
        }
        out
    };
    let x_scale = if is_scatter { Some(axis_scale(xr.0, xr.1, x_axis, inner.width() * 0.8, z, false)) } else { None };

    let mut plot = inner;
    let gap = 5.0 * z;
    let shows = |a: Option<&Axis>| a.map(|a| !a.deleted && !a.no_labels).unwrap_or(true);
    let p_ax = primary.and_then(|r| ax(r.id));
    let s_ax = secondary.and_then(|r| ax(r.id));
    let p_ticks: Vec<(f64, String)> = primary.map(tick_labels).unwrap_or_default();
    let s_ticks: Vec<(f64, String)> = secondary.map(tick_labels).unwrap_or_default();
    let tw = |ticks: &[(f64, String)], ts: &TextStyle| {
        ticks.iter().map(|(_, s)| tx.galley(s, ts, base_size, false)).collect::<Vec<_>>()
    };
    let p_gal = tw(&p_ticks, &label_ts(p_ax));
    let s_gal = tw(&s_ticks, &label_ts(s_ax));
    let line_h = tx.galley("0", &TextStyle::default(), base_size, false).size().y;

    // category / x labels
    let cat_gal: Vec<Arc<Galley>> = if is_scatter {
        let (mn, mx, st) = x_scale.unwrap();
        let mut v = mn;
        let mut out = Vec::new();
        while v <= mx + st * 1e-6 && out.len() < 200 {
            out.push(tx.galley(&fmt_num(v, x_fmt.as_deref(), env), &label_ts(x_axis), base_size, false));
            v += st;
        }
        out
    } else {
        cat_labels.iter().map(|s| tx.galley(s, &label_ts(x_axis), base_size, false)).collect()
    };

    // axis titles
    let p_title = p_ax.and_then(|a| a.title.as_ref().map(|t| (t, a)));
    let x_title = x_axis.and_then(|a| a.title.as_ref().map(|t| (t, a)));

    if manual.is_none() {
        let vw = |g: &[Arc<Galley>]| g.iter().map(|g| g.size().x).fold(0.0, f32::max);
        if horizontal {
            // value labels at the bottom, categories at the left
            if shows(p_ax) {
                plot.max.y -= line_h + gap;
            }
            if shows(x_axis) {
                plot.min.x += vw(&cat_gal) + gap;
            }
            if let Some((t, a)) = x_title {
                plot.min.x += tx.galley(t, &a.title_style, 10.0, true).size().y + gap;
            }
            if let Some((t, a)) = p_title {
                plot.max.y -= tx.galley(t, &a.title_style, 10.0, true).size().y + gap;
            }
        } else {
            if shows(p_ax) && !p_gal.is_empty() {
                plot.min.x += vw(&p_gal) + gap;
            }
            if secondary.is_some() && shows(s_ax) {
                plot.max.x -= vw(&s_gal) + gap;
            }
            if let Some((t, a)) = p_title {
                plot.min.x += tx.galley(t, &a.title_style, 10.0, true).size().y + gap;
            }
            if let Some((t, a)) = x_title {
                plot.max.y -= tx.galley(t, &a.title_style, 10.0, true).size().y + gap;
            }
            if shows(x_axis) {
                plot.max.y -= line_h + gap;
            }
        }
        // leave room so the last label does not hit the edge
        plot.max.x -= 4.0 * z;
        plot.min.y += line_h * 0.5;
    }
    let plot = manual.unwrap_or(plot);
    if plot.width() < 4.0 || plot.height() < 4.0 {
        return;
    }

    // rotate crowded category labels
    let n = ncat.max(1);
    let slot = if horizontal { plot.height() } else { plot.width() } / n as f32;
    let max_lab_w = cat_gal.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let rotate = !horizontal && !is_scatter && max_lab_w > slot * 0.95 && n > 1;
    let skip = if rotate {
        ((line_h * 1.2) / slot).ceil().max(1.0) as usize
    } else if horizontal {
        ((line_h * 1.1) / slot).ceil().max(1.0) as usize
    } else {
        1
    };
    let mut plot = plot;
    if rotate && manual.is_none() {
        let extra = max_lab_w.min(inner.height() * 0.4) * 0.72 - line_h;
        if extra > 0.0 {
            plot.max.y -= extra;
        }
    }
    if let Some(f) = solid(c.plot.fill, Color32::TRANSPARENT) {
        p.rect_filled(plot, 0.0, f);
    }

    // coordinate helpers
    let vpos = |id: u32, v: f64| -> f32 {
        let (mn, mx, _) = scale_of(id);
        let t = ((v - mn) / (mx - mn)) as f32;
        let reverse = ax(id).map(|a| a.reverse).unwrap_or(false);
        let t = if reverse { 1.0 - t } else { t };
        if horizontal { plot.left() + t * plot.width() } else { plot.bottom() - t * plot.height() }
    };
    let cat_reverse = x_axis.map(|a| a.reverse).unwrap_or(false);
    let between = |g: &Group| {
        let va = val_axis_of(g);
        match va.map(|a| a.cross_between.as_str()) {
            Some("midCat") => false,
            Some("between") => true,
            _ => !matches!(g.kind, Kind::Area),
        }
    };
    let cpos = |i: f32, betw: bool| -> f32 {
        let t = if betw { (i + 0.5) / n as f32 } else if n > 1 { i / (n - 1) as f32 } else { 0.5 };
        let t = if cat_reverse { 1.0 - t } else { t };
        if horizontal { plot.bottom() - t * plot.height() } else { plot.left() + t * plot.width() }
    };
    let xpos = |x: f64| -> f32 {
        let (mn, mx, _) = x_scale.unwrap_or((0.0, 1.0, 1.0));
        plot.left() + ((x - mn) / (mx - mn)) as f32 * plot.width()
    };

    // ---- gridlines
    let grid_stroke = |a: Option<&Axis>| -> Option<Stroke> {
        let g = a?.gridlines.as_ref()?;
        let col = solid(g.line, GRID)?;
        Some(Stroke::new(g.line_w.map(|w| (w * 4.0 / 3.0 * z).max(1.0)).unwrap_or(1.0), col))
    };
    if let (Some(r), Some(st)) = (primary, grid_stroke(p_ax)) {
        for (v, _) in &p_ticks {
            let q = vpos(r.id, *v).round() + 0.5;
            if horizontal {
                p.vline(q, plot.y_range(), st);
            } else {
                p.hline(plot.x_range(), q, st);
            }
        }
    }
    if let (Some(st), true) = (grid_stroke(x_axis), is_scatter) {
        let (mn, mx, stp) = x_scale.unwrap();
        let mut v = mn;
        while v <= mx + stp * 1e-6 {
            p.vline(xpos(v).round() + 0.5, plot.y_range(), st);
            v += stp;
        }
    }

    // ---- series
    let mut labels: Vec<(Pos2, String, TextStyle, &str)> = Vec::new();
    for g in &c.groups {
        let vid = val_axis_of(g).map(|a| a.id).unwrap_or(0);
        let (mn, mx, _) = scale_of(vid);
        let base_v = if mn > 0.0 { mn } else if mx < 0.0 { mx } else { 0.0 };
        let base = vpos(vid, base_v);
        let percent = g.grouping == "percentStacked";
        let stacked = g.grouping == "stacked" || percent;
        let totals: Vec<f64> = (0..ncat)
            .map(|i| g.series.iter().map(|s| s.vals.get(i).copied().flatten().unwrap_or(0.0).abs()).sum())
            .collect();
        let norm = |i: usize, v: f64| if percent && totals[i] > 0.0 { v / totals[i] } else { v };
        let betw = between(g);
        match g.kind {
            Kind::Bar { .. } => {
                let m = if stacked { 1 } else { g.series.len().max(1) } as f32;
                let ov = (g.overlap / 100.0).clamp(-1.0, 1.0);
                let gapf = g.gap / 100.0;
                let barw = slot / (m - (m - 1.0) * ov + gapf);
                let cluster = m * barw - (m - 1.0) * ov * barw;
                let mut pos_acc = vec![0.0f64; ncat];
                let mut neg_acc = vec![0.0f64; ncat];
                for (k, s) in g.series.iter().enumerate() {
                    let kk = if stacked { 0.0 } else { k as f32 };
                    for i in 0..ncat {
                        let Some(v) = s.vals.get(i).copied().flatten() else { continue };
                        let v = norm(i, v);
                        let (v0, v1) = if stacked {
                            if v >= 0.0 {
                                let a = pos_acc[i];
                                pos_acc[i] += v;
                                (a, a + v)
                            } else {
                                let a = neg_acc[i];
                                neg_acc[i] += v;
                                (a, a + v)
                            }
                        } else {
                            (base_v, v)
                        };
                        let center = cpos(i as f32, true);
                        let start = center - cluster / 2.0 + kk * barw * (1.0 - ov);
                        let (a, b) = (vpos(vid, v0), vpos(vid, v1));
                        let r = if horizontal {
                            // categories go bottom-up: series 0 sits lowest in the cluster
                            let top = center + cluster / 2.0 - kk * barw * (1.0 - ov) - barw;
                            let _ = start;
                            Rect::from_min_max(Pos2::new(a.min(b), top), Pos2::new(a.max(b), top + barw))
                        } else {
                            Rect::from_min_max(Pos2::new(start, a.min(b)), Pos2::new(start + barw, a.max(b)))
                        };
                        let fill = point_color(g, s, i as u32, env);
                        let pst = s.points.iter().find(|(x, _)| *x == i as u32).map(|x| &x.1);
                        if s.style.fill != Paint::None {
                            p.rect_filled(r, 0.0, fill);
                        }
                        let line = pst.map(|x| x.line).unwrap_or(s.style.line);
                        if let Paint::Solid(lc) = line {
                            p.rect_stroke(r, 0.0, Stroke::new(1.0, lc), egui::StrokeKind::Inside);
                        }
                        if let Some(d) = s.dlbls.as_ref().or(g.dlbls.as_ref()) {
                            if d.show_val {
                                let raw = s.vals[i].unwrap();
                                let txt = fmt_num(raw, d.num_fmt.as_deref().or(s.fmt.as_deref()), env);
                                let pos_kind = if d.pos.is_empty() { if stacked { "ctr" } else { "outEnd" } } else { d.pos.as_str() };
                                let at = match (pos_kind, horizontal) {
                                    ("ctr", _) => r.center(),
                                    ("inEnd", false) => Pos2::new(r.center().x, if v1 >= v0 { r.top() + line_h * 0.6 } else { r.bottom() - line_h * 0.6 }),
                                    ("inBase", false) => Pos2::new(r.center().x, if v1 >= v0 { r.bottom() - line_h * 0.6 } else { r.top() + line_h * 0.6 }),
                                    (_, false) => Pos2::new(r.center().x, if v1 >= v0 { r.top() - line_h * 0.6 } else { r.bottom() + line_h * 0.6 }),
                                    (_, true) => Pos2::new(if v1 >= v0 { r.right() + 4.0 * z } else { r.left() - 4.0 * z }, r.center().y),
                                };
                                let align = if horizontal && pos_kind != "ctr" { if v1 >= v0 { "l" } else { "r" } } else { "c" };
                                labels.push((at, txt, d.text.clone(), align));
                            }
                        }
                    }
                }
            }
            Kind::Line | Kind::Radar => {
                let mut acc = vec![0.0f64; ncat];
                for s in &g.series {
                    let color = solid(s.style.line, auto_color(env.theme, s.idx));
                    let w = s.style.line_w.map(|w| w * 4.0 / 3.0).unwrap_or(3.0) * z;
                    let mut segs: Vec<Vec<Pos2>> = vec![vec![]];
                    let mut pts_all = Vec::new();
                    for i in 0..ncat {
                        match s.vals.get(i).copied().flatten() {
                            Some(v) => {
                                let v = norm(i, v);
                                let v = if stacked {
                                    acc[i] += v;
                                    acc[i]
                                } else {
                                    v
                                };
                                let q = if horizontal {
                                    Pos2::new(vpos(vid, v), cpos(i as f32, betw))
                                } else {
                                    Pos2::new(cpos(i as f32, betw), vpos(vid, v))
                                };
                                segs.last_mut().unwrap().push(q);
                                pts_all.push((i, q));
                            }
                            None => segs.push(vec![]),
                        }
                    }
                    if let Some(col) = color {
                        for sg in &segs {
                            polyline(p, sg, Stroke::new(w.max(0.5), col), s.smooth, s.style.dash);
                        }
                    }
                    if let Some(sym) = marker_symbol(g, s) {
                        let auto = auto_color(env.theme, s.idx);
                        let mk = s.marker.as_ref();
                        let size = mk.and_then(|m| m.size).unwrap_or(5.0) * 4.0 / 3.0 * z;
                        let mf = mk.map(|m| solid(m.style.fill, auto)).unwrap_or(Some(auto));
                        let ml = mk.map(|m| solid(m.style.line, auto)).unwrap_or(Some(auto));
                        for (_, q) in &pts_all {
                            draw_marker(p, *q, &sym, size, mf, ml);
                        }
                    }
                    if let Some(d) = s.dlbls.as_ref().or(g.dlbls.as_ref()) {
                        if d.show_val {
                            for (i, q) in &pts_all {
                                let raw = s.vals[*i].unwrap();
                                labels.push((*q - Vec2::new(0.0, line_h * 0.8), fmt_num(raw, d.num_fmt.as_deref().or(s.fmt.as_deref()), env), d.text.clone(), "c"));
                            }
                        }
                    }
                }
            }
            Kind::Area => {
                let mut acc = vec![0.0f64; ncat];
                for s in &g.series {
                    let color = solid(s.style.fill, auto_color(env.theme, s.idx));
                    let mut top = Vec::new();
                    let mut bottom = Vec::new();
                    for i in 0..ncat {
                        let v = norm(i, s.vals.get(i).copied().flatten().unwrap_or(0.0));
                        let (v0, v1) = if stacked {
                            let a = acc[i];
                            acc[i] += v;
                            (a, a + v)
                        } else {
                            (base_v, v)
                        };
                        let x = cpos(i as f32, betw);
                        if horizontal {
                            top.push(Pos2::new(vpos(vid, v1), x));
                            bottom.push(Pos2::new(vpos(vid, v0), x));
                        } else {
                            top.push(Pos2::new(x, vpos(vid, v1)));
                            bottom.push(Pos2::new(x, vpos(vid, v0)));
                        }
                    }
                    if let Some(col) = color {
                        for i in 0..top.len().saturating_sub(1) {
                            mesh_poly(p, &[bottom[i], top[i], top[i + 1], bottom[i + 1]], col);
                        }
                    }
                    if let Paint::Solid(lc) = s.style.line {
                        polyline(p, &top, Stroke::new(1.0 * z, lc), false, false);
                    }
                    let _ = base;
                }
            }
            Kind::Scatter => {
                for s in &g.series {
                    let auto = auto_color(env.theme, s.idx);
                    let mut pts = Vec::new();
                    for (i, v) in s.vals.iter().enumerate() {
                        let (Some(y), x) = (v, s.xvals.get(i).copied().flatten().unwrap_or((i + 1) as f64)) else { continue };
                        pts.push((i, Pos2::new(xpos(x), vpos(vid, *y))));
                    }
                    let draw_line = !matches!(g.scatter_style.as_str(), "marker" | "none") && s.style.line != Paint::None;
                    if draw_line {
                        if let Some(col) = solid(s.style.line, auto) {
                            let w = s.style.line_w.map(|w| w * 4.0 / 3.0).unwrap_or(3.0) * z;
                            let q: Vec<Pos2> = pts.iter().map(|x| x.1).collect();
                            polyline(p, &q, Stroke::new(w, col), s.smooth || g.scatter_style.starts_with("smooth"), s.style.dash);
                        }
                    }
                    if let Some(sym) = marker_symbol(g, s) {
                        let mk = s.marker.as_ref();
                        let size = mk.and_then(|m| m.size).unwrap_or(5.0) * 4.0 / 3.0 * z;
                        let mf = mk.map(|m| solid(m.style.fill, auto)).unwrap_or(Some(auto));
                        let ml = mk.map(|m| solid(m.style.line, auto)).unwrap_or(Some(auto));
                        for (_, q) in &pts {
                            draw_marker(p, *q, &sym, size, mf, ml);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // ---- axes lines
    if let Some(r) = primary {
        let zero = vpos(r.id, {
            let (mn, mx, _) = scale_of(r.id);
            if mn > 0.0 { mn } else if mx < 0.0 { mx } else { 0.0 }
        });
        let line = x_axis.map(|a| solid(a.line.line, GRID)).unwrap_or(Some(GRID));
        if let (Some(col), false) = (line, x_axis.map(|a| a.deleted).unwrap_or(false)) {
            let st = Stroke::new(1.0, col);
            if is_scatter {
                p.hline(plot.x_range(), plot.bottom().round() - 0.5, st);
            } else if horizontal {
                p.vline(zero.round() + 0.5, plot.y_range(), st);
            } else {
                p.hline(plot.x_range(), zero.round() + 0.5, st);
            }
        }
        if let Some(Paint::Solid(col)) = p_ax.map(|a| a.line.line) {
            if !p_ax.unwrap().deleted {
                let st = Stroke::new(1.0, col);
                if horizontal {
                    p.hline(plot.x_range(), plot.bottom() - 0.5, st);
                } else {
                    p.vline(plot.left() + 0.5, plot.y_range(), st);
                }
            }
        }
    }

    // ---- axis labels
    if shows(p_ax) {
        if let Some(r) = primary {
            for ((v, _), g) in p_ticks.iter().zip(&p_gal) {
                let q = vpos(r.id, *v);
                let pos = if horizontal {
                    Pos2::new(q - g.size().x / 2.0, plot.bottom() + gap * 0.6)
                } else {
                    Pos2::new(plot.left() - gap - g.size().x, q - g.size().y / 2.0)
                };
                tx.draw(g, pos, false);
            }
        }
    }
    if let (Some(r), true) = (secondary, shows(s_ax)) {
        for ((v, _), g) in s_ticks.iter().zip(&s_gal) {
            let q = vpos(r.id, *v);
            tx.draw(g, Pos2::new(plot.right() + gap, q - g.size().y / 2.0), false);
        }
    }
    if shows(x_axis) {
        if is_scatter {
            let (mn, _, st) = x_scale.unwrap();
            for (k, g) in cat_gal.iter().enumerate() {
                let x = xpos(mn + st * k as f64);
                tx.draw(g, Pos2::new(x - g.size().x / 2.0, plot.bottom() + gap * 0.6), false);
            }
        } else {
            for (i, g) in cat_gal.iter().enumerate().take(ncat) {
                if i % skip != 0 {
                    continue;
                }
                let any_betw = c.groups.iter().any(|g| between(g));
                let q = cpos(i as f32, any_betw);
                if horizontal {
                    tx.draw(g, Pos2::new(plot.left() - gap - g.size().x, q - g.size().y / 2.0), false);
                } else if rotate {
                    // 45° rotated, right end at the tick
                    let ang = -std::f32::consts::FRAC_PI_4;
                    let rot = egui::emath::Rot2::from_angle(ang);
                    let end = Pos2::new(q, plot.bottom() + gap * 0.6);
                    let pos = end - rot * Vec2::new(g.size().x, 0.0);
                    tx.draw_rot(g, pos, ang);
                } else {
                    tx.draw(g, Pos2::new(q - g.size().x / 2.0, plot.bottom() + gap * 0.6), false);
                }
            }
        }
    }
    // axis titles
    if let Some((t, a)) = p_title {
        let g = tx.galley(t, &a.title_style, 10.0, true);
        if horizontal {
            tx.draw(&g, Pos2::new(plot.center().x - g.size().x / 2.0, inner.bottom() - g.size().y), a.title_style.bold.unwrap_or(true));
        } else {
            let ang = -std::f32::consts::FRAC_PI_2;
            tx.draw_rot(&g, Pos2::new(inner.left(), plot.center().y + g.size().x / 2.0), ang);
        }
    }
    if let Some((t, a)) = x_title {
        let g = tx.galley(t, &a.title_style, 10.0, true);
        if horizontal {
            tx.draw_rot(&g, Pos2::new(inner.left(), plot.center().y + g.size().x / 2.0), -std::f32::consts::FRAC_PI_2);
        } else {
            tx.draw(&g, Pos2::new(plot.center().x - g.size().x / 2.0, inner.bottom() - g.size().y), a.title_style.bold.unwrap_or(true));
        }
    }
    // data labels on top
    for (at, s, ts, align) in labels {
        let g = tx.galley(&s, &ts, base_size, false);
        let pos = match align {
            "l" => Pos2::new(at.x, at.y - g.size().y / 2.0),
            "r" => Pos2::new(at.x - g.size().x, at.y - g.size().y / 2.0),
            _ => at - g.size() / 2.0,
        };
        tx.draw(&g, pos, false);
    }
}
