//! Slide rendering: theme / master / layout inheritance, shapes, pictures, groups, tables.

use crate::color::{self, ColorCtx, Rgba};
use crate::geom::{self, FillMode, Geometry};
use crate::pkg::{Package, Rel};
use crate::text::{TextCtx, TextEngine, ThemeFonts};
use roxmltree::{Document, Node};
use std::collections::HashMap;
use tiny_skia::{
    FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pattern,
    Pixmap, Point, RadialGradient, Rect, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

pub struct Presentation {
    pub pkg: Package,
    pub cx: f32,
    pub cy: f32,
    pub slides: Vec<String>,
    pres_part: String,
}

impl Presentation {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        let pkg = Package::open(path)?;
        Self::from_package(pkg)
    }

    pub fn from_package(pkg: Package) -> Result<Self, String> {
        let root_rels = pkg.rels("");
        let pres_part = root_rels
            .values()
            .find(|r| r.rtype == "officeDocument")
            .map(|r| r.target.clone())
            .unwrap_or_else(|| "ppt/presentation.xml".to_string());
        let xml = pkg.text(&pres_part).ok_or("presentation.xml not found")?;
        let doc = Document::parse(&xml).map_err(|e| e.to_string())?;
        let root = doc.root_element();
        let (mut cx, mut cy) = (9144000.0, 6858000.0);
        if let Some(sz) = find(root, "sldSz") {
            cx = attr_f(sz, "cx").unwrap_or(cx);
            cy = attr_f(sz, "cy").unwrap_or(cy);
        }
        let rels = pkg.rels(&pres_part);
        let mut slides = Vec::new();
        if let Some(lst) = find(root, "sldIdLst") {
            for s in lst.children().filter(|c| c.is_element()) {
                if let Some(id) = r_id(s) {
                    if let Some(r) = rels.get(id) {
                        slides.push(r.target.clone());
                    }
                }
            }
        }
        Ok(Presentation { pkg, cx, cy, slides, pres_part })
    }
}

// ---------------------------------------------------------------- helpers

pub fn attr_f(n: Node, a: &str) -> Option<f32> {
    n.attribute(a).and_then(|v| v.parse::<f32>().ok())
}

pub fn el<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

fn find<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.descendants().find(|c| c.is_element() && c.tag_name().name() == name)
}

fn path_el<'a, 'i>(n: Node<'a, 'i>, path: &[&str]) -> Option<Node<'a, 'i>> {
    let mut cur = n;
    for p in path {
        cur = el(cur, p)?;
    }
    Some(cur)
}

const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn r_id<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    n.attribute((R_NS, "id"))
}
fn r_attr<'a>(n: Node<'a, '_>, a: &str) -> Option<&'a str> {
    n.attribute((R_NS, a))
}

fn is_true(v: Option<&str>) -> bool {
    matches!(v, Some("1") | Some("true") | Some("on"))
}

// ---------------------------------------------------------------- fills & lines

#[derive(Clone, Debug)]
pub enum Fill {
    None,
    Solid(Rgba),
    Grad { stops: Vec<(f32, Rgba)>, kind: GradKind },
    Image { part: String, crop: [f32; 4], alpha: f32, tile: Option<[f32; 4]>, recolor: Recolor },
    Pattern { fg: Rgba, bg: Rgba, density: f32 },
    Group,
}

#[derive(Clone, Debug, Default)]
pub enum Recolor {
    #[default]
    None,
    Duotone(Rgba, Rgba),
    Gray,
}

impl Recolor {
    fn key(&self) -> String {
        format!("{self:?}")
    }
    fn apply(&self, pm: &mut Pixmap) {
        if matches!(self, Recolor::None) {
            return;
        }
        for px in pm.data_mut().chunks_exact_mut(4) {
            let a = px[3] as f32 / 255.0;
            if a <= 0.0 {
                continue;
            }
            let (r, g, b) = (px[0] as f32 / 255.0 / a, px[1] as f32 / 255.0 / a, px[2] as f32 / 255.0 / a);
            let l = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
            let (nr, ng, nb) = match self {
                Recolor::Duotone(c1, c2) => (c1.r + (c2.r - c1.r) * l, c1.g + (c2.g - c1.g) * l, c1.b + (c2.b - c1.b) * l),
                _ => (l, l, l),
            };
            px[0] = (nr.clamp(0.0, 1.0) * a * 255.0) as u8;
            px[1] = (ng.clamp(0.0, 1.0) * a * 255.0) as u8;
            px[2] = (nb.clamp(0.0, 1.0) * a * 255.0) as u8;
        }
    }
}

#[derive(Clone, Debug)]
pub enum GradKind {
    Linear { angle: f32, scaled: bool },
    Path { focus: [f32; 4] },
}

#[derive(Clone, Debug)]
struct Line {
    width: f32,
    fill: Fill,
    dash: Option<Vec<f32>>,
    cap: LineCap,
    join: LineJoin,
    head: Option<(String, f32, f32)>,
    tail: Option<(String, f32, f32)>,
}

#[derive(Clone, Debug)]
struct Shadow {
    color: Rgba,
    blur: f32,
    dx: f32,
    dy: f32,
    sx: f32,
    sy: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Master,
    Layout,
    Slide,
    Diagram,
    Theme,
}

struct Ctx<'a> {
    cc: ColorCtx,
    fonts: ThemeFonts,
    theme: Option<Node<'a, 'a>>,
    master: Option<Node<'a, 'a>>,
    layout: Option<Node<'a, 'a>>,
    default_text: Option<Node<'a, 'a>>,
    table_styles: Option<Node<'a, 'a>>,
    rels: HashMap<u8, HashMap<String, Rel>>,
    diagram_rels: HashMap<String, Rel>,
    slide_num: usize,
    group_fill: Option<Fill>,
}

impl<'a> Ctx<'a> {
    fn rels(&self, p: Part) -> &HashMap<String, Rel> {
        if p == Part::Diagram {
            return &self.diagram_rels;
        }
        static EMPTY: std::sync::OnceLock<HashMap<String, Rel>> = std::sync::OnceLock::new();
        self.rels.get(&(p as u8)).unwrap_or_else(|| EMPTY.get_or_init(HashMap::new))
    }

    fn master_tx_style(&self, kind: &str) -> Option<Node<'a, 'a>> {
        let ts = el(self.master?, "txStyles")?;
        el(ts, kind)
    }

    fn fmt_scheme_item(&self, list: &str, idx: usize) -> Option<Node<'a, 'a>> {
        let fs = find(self.theme?, "fmtScheme")?;
        let l = el(fs, list)?;
        l.children().filter(|c| c.is_element()).nth(idx.checked_sub(1)?)
    }
}

/// Parse a fill element (solidFill, gradFill, ...) itself.
fn parse_fill_el(n: Node, ctx: &Ctx, part: Part, ph: Option<Rgba>) -> Option<Fill> {
    match n.tag_name().name() {
        "noFill" => Some(Fill::None),
        "solidFill" => Some(Fill::Solid(color::child_color(n, &ctx.cc, ph).unwrap_or(Rgba::BLACK))),
        "gradFill" => {
            let mut stops: Vec<(f32, Rgba)> = el(n, "gsLst")
                .map(|l| {
                    l.children()
                        .filter(|c| c.is_element())
                        .filter_map(|gs| {
                            let pos = attr_f(gs, "pos").unwrap_or(0.0) / 100000.0;
                            Some((pos, color::child_color(gs, &ctx.cc, ph)?))
                        })
                        .collect()
                })
                .unwrap_or_default();
            stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            if stops.is_empty() {
                return Some(Fill::None);
            }
            let kind = if let Some(p) = el(n, "path") {
                let f = el(p, "fillToRect");
                let g = |a: &str| f.and_then(|f| attr_f(f, a)).unwrap_or(0.0) / 100000.0;
                GradKind::Path { focus: [g("l"), g("t"), g("r"), g("b")] }
            } else {
                let lin = el(n, "lin");
                GradKind::Linear {
                    angle: lin.and_then(|l| attr_f(l, "ang")).unwrap_or(0.0) / 60000.0,
                    scaled: is_true(lin.and_then(|l| l.attribute("scaled"))),
                }
            };
            Some(Fill::Grad { stops, kind })
        }
        "blipFill" => {
            let blip = el(n, "blip")?;
            let id = r_attr(blip, "embed").or_else(|| r_attr(blip, "link"))?;
            let rel = ctx.rels(part).get(id)?;
            let mut crop = [0.0; 4];
            if let Some(sr) = el(n, "srcRect") {
                for (i, a) in ["l", "t", "r", "b"].iter().enumerate() {
                    crop[i] = attr_f(sr, a).unwrap_or(0.0) / 100000.0;
                }
            }
            let alpha = el(blip, "alphaModFix").and_then(|a| attr_f(a, "amt")).map(|v| v / 100000.0).unwrap_or(1.0);
            let recolor = if let Some(d) = el(blip, "duotone") {
                let cs: Vec<Rgba> = d.children().filter(|c| c.is_element()).filter_map(|c| color::parse_color(c, &ctx.cc, ph)).collect();
                if cs.len() == 2 { Recolor::Duotone(cs[0], cs[1]) } else { Recolor::None }
            } else if el(blip, "grayscl").is_some() {
                Recolor::Gray
            } else {
                Recolor::None
            };
            let tile = el(n, "tile").map(|t| {
                let g = |a: &str, d: f32| attr_f(t, a).unwrap_or(d);
                [g("tx", 0.0), g("ty", 0.0), g("sx", 100000.0) / 100000.0, g("sy", 100000.0) / 100000.0]
            });
            Some(Fill::Image { part: rel.target.clone(), crop, alpha, tile, recolor })
        }
        "pattFill" => {
            let fg = el(n, "fgClr").and_then(|c| color::child_color(c, &ctx.cc, ph)).unwrap_or(Rgba::BLACK);
            let bg = el(n, "bgClr").and_then(|c| color::child_color(c, &ctx.cc, ph)).unwrap_or(Rgba::WHITE);
            let prst = n.attribute("prst").unwrap_or("pct50");
            let density = prst
                .strip_prefix("pct")
                .and_then(|v| v.parse::<f32>().ok())
                .map(|v| v / 100.0)
                .unwrap_or(if prst.starts_with("lt") { 0.25 } else if prst.starts_with("dk") { 0.5 } else { 0.35 });
            Some(Fill::Pattern { fg, bg, density })
        }
        "grpFill" => Some(Fill::Group),
        _ => None,
    }
}

/// Find a fill among the children of `parent`.
fn parse_fill_in(parent: Node, ctx: &Ctx, part: Part, ph: Option<Rgba>) -> Option<Fill> {
    parent.children().filter(|c| c.is_element()).find_map(|c| parse_fill_el(c, ctx, part, ph))
}

fn style_ref_color(style: Option<Node>, name: &str, ctx: &Ctx) -> Option<(usize, Option<Rgba>)> {
    let r = el(style?, name)?;
    let idx = r.attribute("idx").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    Some((idx, color::child_color(r, &ctx.cc, None)))
}

fn fill_from_style(style: Option<Node>, ctx: &Ctx, part: Part) -> Option<Fill> {
    let (idx, c) = style_ref_color(style, "fillRef", ctx)?;
    if idx == 0 {
        return Some(Fill::None);
    }
    let _ = part;
    let item = if idx >= 1000 { ctx.fmt_scheme_item("bgFillStyleLst", idx - 1000)? } else { ctx.fmt_scheme_item("fillStyleLst", idx)? };
    parse_fill_el(item, ctx, Part::Theme, c)
}

fn parse_line(lns: &[Node], style_ln: Option<(Node, Option<Rgba>)>, ctx: &Ctx, part: Part) -> Option<Line> {
    // chain: explicit ln nodes, then theme line style
    let mut chain: Vec<(Node, Option<Rgba>)> = lns.iter().map(|n| (*n, None)).collect();
    if let Some(s) = style_ln {
        chain.push(s);
    }
    if chain.is_empty() {
        return None;
    }
    let mut fill = None;
    for (n, ph) in &chain {
        if let Some(f) = parse_fill_in(*n, ctx, part, *ph) {
            fill = Some(f);
            break;
        }
    }
    let fill = fill.unwrap_or(Fill::None);
    if matches!(fill, Fill::None) {
        return None;
    }
    let width = chain.iter().find_map(|(n, _)| attr_f(*n, "w")).unwrap_or(9525.0);
    let cap = match chain.iter().find_map(|(n, _)| n.attribute("cap")) {
        Some("rnd") => LineCap::Round,
        Some("sq") => LineCap::Square,
        _ => LineCap::Butt,
    };
    let join = chain
        .iter()
        .find_map(|(n, _)| {
            n.children().find_map(|c| match c.tag_name().name() {
                "round" => Some(LineJoin::Round),
                "bevel" => Some(LineJoin::Bevel),
                "miter" => Some(LineJoin::Miter),
                _ => None,
            })
        })
        .unwrap_or(LineJoin::Round);
    let dash = chain.iter().find_map(|(n, _)| el(*n, "prstDash").and_then(|d| d.attribute("val"))).and_then(|d| {
        let sq = cap != LineCap::Butt;
        let v: Vec<f32> = match d {
            "dash" => vec![4.0, 3.0],
            "sysDash" => vec![3.0, 1.0],
            "sysDot" => vec![1.0, 1.0],
            "dot" => vec![1.0, 3.0],
            "dashDot" => vec![4.0, 3.0, 1.0, 3.0],
            "lgDash" => vec![8.0, 3.0],
            "lgDashDot" => vec![8.0, 3.0, 1.0, 3.0],
            "lgDashDotDot" => vec![8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
            "sysDashDot" => vec![3.0, 1.0, 1.0, 1.0],
            "sysDashDotDot" => vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            _ => return None,
        };
        // with round/square caps, dashes grow by the cap; shrink to compensate
        Some(v.iter().enumerate().map(|(i, x)| if sq { if i % 2 == 0 { (x - 1.0).max(0.01) } else { x + 1.0 } } else { *x }).collect())
    });
    let end = |name: &str| -> Option<(String, f32, f32)> {
        let e = chain.iter().find_map(|(n, _)| el(*n, name))?;
        let t = e.attribute("type").unwrap_or("none");
        if t == "none" {
            return None;
        }
        let sz = |v: Option<&str>| match v {
            Some("sm") => 2.0,
            Some("lg") => 5.0,
            _ => 3.0,
        };
        Some((t.to_string(), sz(e.attribute("w")), sz(e.attribute("len"))))
    };
    Some(Line { width, fill, dash, cap, join, head: end("headEnd"), tail: end("tailEnd") })
}

fn parse_shadow(effect_lst: Option<Node>, ctx: &Ctx, ph: Option<Rgba>) -> Option<Shadow> {
    let s = el(effect_lst?, "outerShdw")?;
    let color = color::child_color(s, &ctx.cc, ph).unwrap_or(Rgba { a: 0.4, ..Rgba::BLACK });
    let blur = attr_f(s, "blurRad").unwrap_or(0.0);
    let dist = attr_f(s, "dist").unwrap_or(0.0);
    let dir = attr_f(s, "dir").unwrap_or(0.0) / 60000.0;
    let sx = attr_f(s, "sx").unwrap_or(100000.0) / 100000.0;
    let sy = attr_f(s, "sy").unwrap_or(100000.0) / 100000.0;
    let r = dir.to_radians();
    Some(Shadow { color, blur, dx: dist * r.cos(), dy: dist * r.sin(), sx, sy })
}

// ---------------------------------------------------------------- renderer

pub struct Renderer {
    pub text: TextEngine,
    images: HashMap<String, Option<Pixmap>>,
    skip_text: bool,
}

struct Xfrm {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rot: f32,
    flip_h: bool,
    flip_v: bool,
}

fn parse_xfrm(n: Node) -> Option<Xfrm> {
    let off = el(n, "off");
    let ext = el(n, "ext");
    if off.is_none() && ext.is_none() {
        return None;
    }
    Some(Xfrm {
        x: off.and_then(|o| attr_f(o, "x")).unwrap_or(0.0),
        y: off.and_then(|o| attr_f(o, "y")).unwrap_or(0.0),
        w: ext.and_then(|o| attr_f(o, "cx")).unwrap_or(0.0),
        h: ext.and_then(|o| attr_f(o, "cy")).unwrap_or(0.0),
        rot: attr_f(n, "rot").unwrap_or(0.0) / 60000.0,
        flip_h: is_true(n.attribute("flipH")),
        flip_v: is_true(n.attribute("flipV")),
    })
}

impl Xfrm {
    fn shape_transform(&self) -> Transform {
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        let mut t = Transform::from_translate(self.x, self.y);
        if self.rot != 0.0 {
            t = t.pre_concat(Transform::from_rotate_at(self.rot, cx, cy));
        }
        if self.flip_h || self.flip_v {
            let sx = if self.flip_h { -1.0 } else { 1.0 };
            let sy = if self.flip_v { -1.0 } else { 1.0 };
            t = t.pre_concat(Transform::from_translate(cx, cy)).pre_scale(sx, sy).pre_translate(-cx, -cy);
        }
        t
    }
    fn text_transform(&self) -> Transform {
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        let mut rot = self.rot;
        if self.flip_v {
            rot += 180.0;
        }
        let mut t = Transform::from_translate(self.x, self.y);
        if rot != 0.0 {
            t = t.pre_concat(Transform::from_rotate_at(rot, cx, cy));
        }
        t
    }
}

fn ph_info(sp: Node) -> Option<(String, Option<String>)> {
    let nv = sp.children().find(|c| c.is_element() && c.tag_name().name().starts_with("nv"))?;
    let nvpr = el(nv, "nvPr")?;
    let ph = el(nvpr, "ph")?;
    Some((ph.attribute("type").unwrap_or("obj").to_string(), ph.attribute("idx").map(|s| s.to_string())))
}

fn master_type(t: &str) -> &str {
    match t {
        "ctrTitle" | "title" => "title",
        "dt" | "ftr" | "sldNum" | "hdr" => t,
        _ => "body",
    }
}

fn find_ph<'a>(tree: Node<'a, 'a>, ty: &str, idx: Option<&str>, is_master: bool) -> Option<Node<'a, 'a>> {
    let phs: Vec<(Node, String, Option<String>)> = tree
        .descendants()
        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "sp" | "pic" | "graphicFrame"))
        .filter_map(|n| ph_info(n).map(|(t, i)| (n, t, i)))
        .collect();
    if is_master {
        let mt = master_type(ty);
        return phs.iter().find(|(_, t, _)| master_type(t) == mt).map(|p| p.0);
    }
    if let Some(i) = idx {
        if let Some(p) = phs.iter().find(|(_, _, pi)| pi.as_deref() == Some(i)) {
            return Some(p.0);
        }
    }
    if let Some(p) = phs.iter().find(|(_, t, _)| t == ty) {
        return Some(p.0);
    }
    let mt = master_type(ty);
    if ty != "obj" && ty != "body" {
        return phs.iter().find(|(_, t, _)| master_type(t) == mt && t != "obj").map(|p| p.0);
    }
    None
}

const MEDIUM_STYLE_2_ACCENT_1: &str = r#"<a:tblStyle xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" styleId="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" styleName="Medium Style 2 - Accent 1"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="dk1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:left><a:right><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:right><a:top><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:top><a:bottom><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:bottom><a:insideH><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:insideH><a:insideV><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:insideV></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="20000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1H><a:band2H><a:tcStyle><a:tcBdr/></a:tcStyle></a:band2H><a:band1V><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1V><a:band2V><a:tcStyle><a:tcBdr/></a:tcStyle></a:band2V><a:lastCol><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:lastCol><a:firstCol><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstCol><a:lastRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:top><a:ln w="38100" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:top></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:lastRow><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:bottom><a:ln w="38100" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:bottom></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle>"#;

impl Renderer {
    pub fn new() -> Self {
        Renderer { text: TextEngine::new(), images: HashMap::new(), skip_text: false }
    }

    /// Render slide `idx` to a pixmap `width_px` wide.
    pub fn render(&mut self, pres: &Presentation, idx: usize, width_px: u32) -> Pixmap {
        let scale = width_px as f32 / pres.cx;
        let height_px = (pres.cy * scale).round().max(1.0) as u32;
        let mut pm = Pixmap::new(width_px.max(1), height_px).unwrap();
        pm.fill(tiny_skia::Color::WHITE);
        let Some(slide_part) = pres.slides.get(idx) else { return pm };
        let pkg = &pres.pkg;

        let slide_rels = pkg.rels(slide_part);
        let layout_part = slide_rels.values().find(|r| r.rtype == "slideLayout").map(|r| r.target.clone());
        let layout_rels = layout_part.as_deref().map(|p| pkg.rels(p)).unwrap_or_default();
        let master_part = layout_rels.values().find(|r| r.rtype == "slideMaster").map(|r| r.target.clone());
        let master_rels = master_part.as_deref().map(|p| pkg.rels(p)).unwrap_or_default();
        let theme_part = master_rels.values().find(|r| r.rtype == "theme").map(|r| r.target.clone());
        let pres_rels = pkg.rels(&pres.pres_part);
        let tstyle_part = pres_rels.values().find(|r| r.rtype == "tableStyles").map(|r| r.target.clone());

        let s_slide = pkg.text(slide_part).unwrap_or_default();
        let s_layout = layout_part.as_deref().and_then(|p| pkg.text(p)).unwrap_or_default();
        let s_master = master_part.as_deref().and_then(|p| pkg.text(p)).unwrap_or_default();
        let s_theme = theme_part.as_deref().and_then(|p| pkg.text(p)).unwrap_or_default();
        let s_pres = pkg.text(&pres.pres_part).unwrap_or_default();
        let s_tstyle = tstyle_part.as_deref().and_then(|p| pkg.text(p)).unwrap_or_default();

        let d_slide = Document::parse(&s_slide).ok();
        let d_layout = Document::parse(&s_layout).ok();
        let d_master = Document::parse(&s_master).ok();
        let d_theme = Document::parse(&s_theme).ok();
        let d_pres = Document::parse(&s_pres).ok();
        let d_tstyle = Document::parse(&s_tstyle).ok();
        let Some(d_slide) = d_slide else { return pm };

        let slide = d_slide.root_element();
        let layout = d_layout.as_ref().map(|d| d.root_element());
        let master = d_master.as_ref().map(|d| d.root_element());
        let theme = d_theme.as_ref().map(|d| d.root_element());

        // colours
        let mut cc = ColorCtx::default();
        if let Some(cs) = theme.and_then(|t| find(t, "clrScheme")) {
            for c in cs.children().filter(|c| c.is_element()) {
                if let Some(col) = color::child_color(c, &cc, None) {
                    cc.scheme.insert(c.tag_name().name().to_string(), col);
                }
            }
        }
        if let Some(m) = master.and_then(|m| el(m, "clrMap")) {
            for a in m.attributes() {
                cc.map.insert(a.name().to_string(), a.value().to_string());
            }
        }
        for n in [layout, Some(slide)].into_iter().flatten() {
            if let Some(o) = el(n, "clrMapOvr").and_then(|o| el(o, "overrideClrMapping")) {
                for a in o.attributes() {
                    cc.map.insert(a.name().to_string(), a.value().to_string());
                }
            }
        }

        // fonts
        let mut fonts = ThemeFonts::default();
        if let Some(fs) = theme.and_then(|t| find(t, "fontScheme")) {
            let get = |kind: &str, script: &str| -> String {
                let Some(f) = el(fs, kind) else { return String::new() };
                let v = el(f, script).and_then(|n| n.attribute("typeface")).unwrap_or("").to_string();
                if script == "ea" && v.is_empty() {
                    return f
                        .children()
                        .find(|c| c.tag_name().name() == "font" && c.attribute("script") == Some("Jpan"))
                        .and_then(|c| c.attribute("typeface"))
                        .unwrap_or("")
                        .to_string();
                }
                v
            };
            fonts.major_latin = get("majorFont", "latin");
            fonts.minor_latin = get("minorFont", "latin");
            fonts.major_ea = get("majorFont", "ea");
            fonts.minor_ea = get("minorFont", "ea");
        }
        if fonts.minor_latin.is_empty() {
            fonts.minor_latin = "Calibri".into();
        }
        if fonts.major_latin.is_empty() {
            fonts.major_latin = fonts.minor_latin.clone();
        }

        let theme_rels = theme_part.as_deref().map(|p| pkg.rels(p)).unwrap_or_default();
        let mut rels = HashMap::new();
        rels.insert(Part::Theme as u8, theme_rels);
        rels.insert(Part::Master as u8, master_rels);
        rels.insert(Part::Layout as u8, layout_rels);
        rels.insert(Part::Slide as u8, slide_rels);
        let builtin_ts = Document::parse(MEDIUM_STYLE_2_ACCENT_1).ok();
        let _ = &builtin_ts;

        let mut ctx = Ctx {
            cc,
            fonts,
            theme,
            master,
            layout,
            default_text: d_pres.as_ref().and_then(|d| el(d.root_element(), "defaultTextStyle")),
            table_styles: d_tstyle.as_ref().map(|d| d.root_element()),
            rels,
            diagram_rels: HashMap::new(),
            slide_num: idx + 1,
            group_fill: None,
        };

        let base = Transform::from_scale(scale, scale);

        // background
        let bg_src = [(Some(slide), Part::Slide), (layout, Part::Layout), (master, Part::Master)];
        for (n, part) in bg_src {
            let Some(n) = n else { continue };
            if let Some(bg) = el(n, "cSld").and_then(|c| el(c, "bg")) {
                let fill = if let Some(bp) = el(bg, "bgPr") {
                    parse_fill_in(bp, &ctx, part, None)
                } else if let Some(br) = el(bg, "bgRef") {
                    let idx = br.attribute("idx").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                    let c = color::child_color(br, &ctx.cc, None);
                    if idx >= 1001 {
                        ctx.fmt_scheme_item("bgFillStyleLst", idx - 1000).and_then(|f| parse_fill_el(f, &ctx, Part::Theme, c))
                    } else {
                        c.map(Fill::Solid)
                    }
                } else {
                    None
                };
                if let Some(f) = fill {
                    let path = PathBuilder::from_rect(Rect::from_xywh(0.0, 0.0, pres.cx, pres.cy).unwrap());
                    self.fill_path(pkg, &path, &f, (0.0, 0.0, pres.cx, pres.cy), base, &mut pm, 1.0);
                }
                break;
            }
        }

        let show = |n: Option<Node>| n.map(|n| n.attribute("showMasterSp") != Some("0")).unwrap_or(true);
        let slide_shows_master = show(Some(slide));
        if slide_shows_master && show(layout) {
            if let Some(tree) = master.and_then(|m| el(m, "cSld")).and_then(|c| el(c, "spTree")) {
                self.draw_tree(pkg, &mut ctx, tree, Part::Master, base, &mut pm);
            }
        }
        if slide_shows_master {
            if let Some(tree) = layout.and_then(|m| el(m, "cSld")).and_then(|c| el(c, "spTree")) {
                self.draw_tree(pkg, &mut ctx, tree, Part::Layout, base, &mut pm);
            }
        }
        if let Some(tree) = el(slide, "cSld").and_then(|c| el(c, "spTree")) {
            self.draw_tree(pkg, &mut ctx, tree, Part::Slide, base, &mut pm);
        }
        pm
    }

    fn draw_tree<'a>(&mut self, pkg: &Package, ctx: &mut Ctx<'a>, tree: Node<'a, 'a>, part: Part, xf: Transform, pm: &mut Pixmap) {
        for c in tree.children().filter(|c| c.is_element()) {
            self.draw_element(pkg, ctx, c, part, xf, pm);
        }
    }

    fn draw_element<'a>(&mut self, pkg: &Package, ctx: &mut Ctx<'a>, c: Node<'a, 'a>, part: Part, xf: Transform, pm: &mut Pixmap) {
        let name = c.tag_name().name();
        // placeholders on master/layout are templates only
        if matches!(part, Part::Master | Part::Layout) && ph_info(c).is_some() {
            return;
        }
        match name {
            "sp" | "cxnSp" => self.draw_sp(pkg, ctx, c, part, xf, pm),
            "pic" => self.draw_sp(pkg, ctx, c, part, xf, pm),
            "grpSp" => self.draw_group(pkg, ctx, c, part, xf, pm),
            "graphicFrame" => self.draw_frame(pkg, ctx, c, part, xf, pm),
            "AlternateContent" => {
                let pick = el(c, "Fallback").or_else(|| el(c, "Choice"));
                if let Some(p) = pick {
                    for e in p.children().filter(|e| e.is_element()) {
                        self.draw_element(pkg, ctx, e, part, xf, pm);
                    }
                }
            }
            _ => {}
        }
    }

    fn draw_group<'a>(&mut self, pkg: &Package, ctx: &mut Ctx<'a>, g: Node<'a, 'a>, part: Part, xf: Transform, pm: &mut Pixmap) {
        let gpr = el(g, "grpSpPr");
        let mut t = xf;
        if let Some(x) = gpr.and_then(|p| el(p, "xfrm")) {
            if let Some(gx) = parse_xfrm(x) {
                let ch_off = el(x, "chOff");
                let ch_ext = el(x, "chExt");
                let chx = ch_off.and_then(|o| attr_f(o, "x")).unwrap_or(gx.x);
                let chy = ch_off.and_then(|o| attr_f(o, "y")).unwrap_or(gx.y);
                let chw = ch_ext.and_then(|o| attr_f(o, "cx")).unwrap_or(gx.w);
                let chh = ch_ext.and_then(|o| attr_f(o, "cy")).unwrap_or(gx.h);
                let sx = if chw > 0.0 { gx.w / chw } else { 1.0 };
                let sy = if chh > 0.0 { gx.h / chh } else { 1.0 };
                t = xf.pre_concat(gx.shape_transform()).pre_scale(sx, sy).pre_translate(-chx, -chy);
            }
        }
        let saved = ctx.group_fill.clone();
        if let Some(p) = gpr {
            if let Some(f) = parse_fill_in(p, ctx, part, None) {
                if !matches!(f, Fill::Group) {
                    ctx.group_fill = Some(f);
                }
            }
        }
        for c in g.children().filter(|c| c.is_element()) {
            self.draw_element(pkg, ctx, c, part, t, pm);
        }
        ctx.group_fill = saved;
    }

    /// Shapes, connectors and pictures.
    fn draw_sp<'a>(&mut self, pkg: &Package, ctx: &mut Ctx<'a>, sp: Node<'a, 'a>, part: Part, xf: Transform, pm: &mut Pixmap) {
        let sppr = el(sp, "spPr");
        let style = el(sp, "style");

        // placeholder inheritance (slide -> layout -> master; layout -> master)
        let mut inherited: Vec<Node> = Vec::new();
        let ph = ph_info(sp);
        if let Some((ty, idx)) = &ph {
            if part == Part::Slide {
                let lay_ph = ctx.layout.and_then(|l| find_ph(l, ty, idx.as_deref(), false));
                if let Some(l) = lay_ph {
                    inherited.push(l);
                }
                let mty = lay_ph.and_then(ph_info).map(|p| p.0).unwrap_or(ty.clone());
                if let Some(m) = ctx.master.and_then(|m| find_ph(m, &mty, None, true)) {
                    inherited.push(m);
                }
            }
        }
        let sppr_chain: Vec<Node> = std::iter::once(sppr).flatten().chain(inherited.iter().filter_map(|n| el(*n, "spPr"))).collect();

        let Some(xfrm) = sppr_chain.iter().find_map(|p| el(*p, "xfrm").and_then(parse_xfrm)) else {
            return;
        };
        let (w, h) = (xfrm.w, xfrm.h);

        // geometry
        let geom = sppr_chain
            .iter()
            .find_map(|p| {
                if let Some(pg) = el(*p, "prstGeom") {
                    let adj: Vec<(String, String)> = el(pg, "avLst")
                        .map(|a| {
                            a.children()
                                .filter(|c| c.is_element())
                                .map(|g| (g.attribute("name").unwrap_or("").to_string(), g.attribute("fmla").unwrap_or("").to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    return geom::preset(pg.attribute("prst").unwrap_or("rect"), w as f64, h as f64, &adj);
                }
                el(*p, "custGeom").map(|cg| geom::custom(cg, w as f64, h as f64))
            })
            .unwrap_or_else(|| geom::rect(w as f64, h as f64));

        let sxf = xf.pre_concat(xfrm.shape_transform());
        let is_pic = sp.tag_name().name() == "pic";

        // fill
        let mut fill = sppr_chain.iter().find_map(|p| parse_fill_in(*p, ctx, part, None));
        if fill.is_none() && !is_pic {
            fill = fill_from_style(style, ctx, part);
        }
        if matches!(fill, Some(Fill::Group)) {
            fill = ctx.group_fill.clone();
        }
        if is_true(sp.attribute("useBgFill")) {
            fill = Some(Fill::Solid(ctx.cc.scheme_color("bg1")));
        }
        if is_pic {
            if let Some(bf) = el(sp, "blipFill") {
                fill = parse_fill_el(bf, ctx, part, None);
            }
        }

        // line
        let lns: Vec<Node> = sppr_chain.iter().filter_map(|p| el(*p, "ln")).collect();
        let style_ln = style_ref_color(style, "lnRef", ctx)
            .filter(|(i, _)| *i > 0)
            .and_then(|(i, c)| ctx.fmt_scheme_item("lnStyleLst", i).map(|n| (n, c)));
        let line = parse_line(&lns, style_ln, ctx, part);

        // effects (shadow)
        let effect = sppr_chain.iter().find_map(|p| el(*p, "effectLst"));
        let shadow = if let Some(e) = effect {
            parse_shadow(Some(e), ctx, None)
        } else if let Some((i, c)) = style_ref_color(style, "effectRef", ctx).filter(|(i, _)| *i > 0) {
            ctx.fmt_scheme_item("effectStyleLst", i).and_then(|es| parse_shadow(el(es, "effectLst"), ctx, c))
        } else {
            None
        };

        let bounds = (0.0, 0.0, w, h);
        if let Some(sh) = &shadow {
            let has_fill = fill.as_ref().map(|f| !matches!(f, Fill::None)).unwrap_or(false);
            if has_fill || line.is_some() {
                self.draw_shadow(&geom, sh, sxf, xf, &xfrm, pm, has_fill, line.as_ref());
            }
        }

        if let Some(f) = &fill {
            for gp in &geom.paths {
                if gp.fill == FillMode::None {
                    continue;
                }
                let f2 = shade_fill(f, gp.fill);
                self.fill_path(pkg, &gp.path, &f2, bounds, sxf, pm, 1.0);
            }
        }
        if let Some(l) = &line {
            for gp in &geom.paths {
                if gp.stroke {
                    self.stroke_path(pkg, &gp.path, l, bounds, sxf, pm);
                }
            }
        }

        // text
        let tx = el(sp, "txBody");
        if let (Some(tx), false) = (tx, self.skip_text) {
            let tctx = self.text_ctx(ctx, sp, ph.as_ref().map(|p| p.0.as_str()), &inherited, style);
            let rect = geom.text_rect;
            let txf = xf.pre_concat(xfrm.text_transform());
            self.text.draw(&tctx, tx, rect, txf, Some(pm));
        }
    }

    fn text_ctx<'a, 'c>(&self, ctx: &'c Ctx<'a>, sp: Node<'a, 'a>, ph_type: Option<&str>, inherited: &[Node<'a, 'a>], style: Option<Node<'a, 'a>>) -> TextCtx<'a, 'c> {
        let mut lst = Vec::new();
        let mut body = Vec::new();
        let mut own_lst = false;
        if let Some(tx) = el(sp, "txBody") {
            if let Some(l) = el(tx, "lstStyle") {
                lst.push(l);
                own_lst = true;
            }
        }
        for n in inherited {
            if let Some(tx) = el(*n, "txBody") {
                if let Some(l) = el(tx, "lstStyle") {
                    lst.push(l);
                }
                if let Some(b) = el(tx, "bodyPr") {
                    body.push(b);
                }
            }
        }
        match ph_type {
            Some(t) => {
                let kind = match master_type(t) {
                    "title" => "titleStyle",
                    "body" => "bodyStyle",
                    _ => "otherStyle",
                };
                if let Some(s) = ctx.master_tx_style(kind) {
                    lst.push(s);
                }
            }
            None => {
                if let Some(d) = ctx.default_text {
                    lst.push(d);
                }
                if let Some(s) = ctx.master_tx_style("otherStyle") {
                    lst.push(s);
                }
            }
        }
        if ph_type.is_some() {
            if let Some(d) = ctx.default_text {
                lst.push(d);
            }
        }
        let font_ref = style.and_then(|s| el(s, "fontRef"));
        TextCtx {
            lst,
            body,
            font_ref_color: font_ref.and_then(|f| color::child_color(f, &ctx.cc, None)),
            font_ref_major: font_ref.and_then(|f| f.attribute("idx")).map(|i| i == "major"),
            cc: &ctx.cc,
            fonts: &ctx.fonts,
            slide_num: ctx.slide_num,
            force_bold: None,
            force_color: None,
            insets: None,
            anchor: None,
            own_lst,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_shadow(&mut self, geom: &Geometry, sh: &Shadow, sxf: Transform, xf: Transform, xfrm: &Xfrm, pm: &mut Pixmap, has_fill: bool, line: Option<&Line>) {
        // device-space bounds of the shadow
        let sc = (xf.sx * xf.sx + xf.ky * xf.ky).sqrt();
        let blur_px = sh.blur * sc;
        let mut pb = PathBuilder::new();
        for gp in &geom.paths {
            pb.push_path(&gp.path);
        }
        let Some(all) = pb.finish() else { return };
        // shadow scale relative to shape origin (top-left in PowerPoint's default alignment b)
        let (cx, cy) = (xfrm.w / 2.0, xfrm.h / 2.0);
        let local = Transform::from_translate(cx, cy).pre_scale(sh.sx, sh.sy).pre_translate(-cx, -cy);
        let dxf = xf.pre_translate(sh.dx, sh.dy).pre_concat(xfrm.shape_transform()).pre_concat(local);
        let Some(dev) = all.clone().transform(dxf) else { return };
        let b = dev.bounds();
        let pad = blur_px.ceil() + 2.0;
        let x0 = (b.left() - pad).floor().max(0.0);
        let y0 = (b.top() - pad).floor().max(0.0);
        let x1 = (b.right() + pad).ceil().min(pm.width() as f32);
        let y1 = (b.bottom() + pad).ceil().min(pm.height() as f32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (tw, th) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let Some(mut tmp) = Pixmap::new(tw, th) else { return };
        let mut paint = Paint::default();
        paint.set_color(Rgba { a: 1.0, ..sh.color }.to_skia());
        let t2 = Transform::from_translate(-x0, -y0).pre_concat(dxf);
        if has_fill {
            tmp.fill_path(&all, &paint, FillRule::EvenOdd, t2, None);
        }
        if let Some(l) = line {
            let stroke = Stroke { width: l.width, ..Default::default() };
            tmp.stroke_path(&all, &paint, &stroke, t2, None);
        }
        if blur_px > 0.5 {
            box_blur(&mut tmp, blur_px / 2.0);
        }
        let _ = sxf;
        let mut pp = tiny_skia::PixmapPaint::default();
        pp.opacity = sh.color.a;
        pm.draw_pixmap(x0 as i32, y0 as i32, tmp.as_ref(), &pp, Transform::identity(), None);
    }

    fn image(&mut self, pkg: &Package, part: &str, recolor: &Recolor) -> Option<&Pixmap> {
        let key = format!("{part}|{}", recolor.key());
        if !self.images.contains_key(&key) {
            let mut img = pkg.get(part).and_then(decode_image);
            if let Some(i) = img.as_mut() {
                recolor.apply(i);
            }
            self.images.insert(key.clone(), img);
        }
        self.images.get(&key).and_then(|o| o.as_ref())
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_path(&mut self, pkg: &Package, path: &Path, fill: &Fill, bounds: (f32, f32, f32, f32), xf: Transform, pm: &mut Pixmap, opacity: f32) {
        let (bx, by, bw, bh) = bounds;
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        match fill {
            Fill::None | Fill::Group => return,
            Fill::Solid(c) => {
                let mut c = *c;
                c.a *= opacity;
                paint.set_color(c.to_skia());
            }
            Fill::Pattern { fg, bg, density } => {
                let mix = |a: f32, b: f32| a * density + b * (1.0 - density);
                let c = Rgba { r: mix(fg.r, bg.r), g: mix(fg.g, bg.g), b: mix(fg.b, bg.b), a: mix(fg.a, bg.a) * opacity };
                paint.set_color(c.to_skia());
            }
            Fill::Grad { stops, kind } => {
                let gs: Vec<GradientStop> = stops.iter().map(|(p, c)| GradientStop::new(*p, c.to_skia())).collect();
                let shader = match kind {
                    GradKind::Linear { angle, scaled } => {
                        let r = angle.to_radians();
                        let (c, s) = (r.cos(), r.sin());
                        let (p0, p1) = if *scaled || bw == bh {
                            let l = (c.abs() + s.abs()) / 2.0;
                            ((0.5 - c * l, 0.5 - s * l), (0.5 + c * l, 0.5 + s * l))
                        } else {
                            // angle in shape space: project corners onto the direction
                            let l = (bw * c.abs() + bh * s.abs()) / 2.0;
                            ((0.5 - c * l / bw, 0.5 - s * l / bh), (0.5 + c * l / bw, 0.5 + s * l / bh))
                        };
                        LinearGradient::new(
                            Point::from_xy(bx + p0.0 * bw, by + p0.1 * bh),
                            Point::from_xy(bx + p1.0 * bw, by + p1.1 * bh),
                            gs,
                            SpreadMode::Pad,
                            Transform::identity(),
                        )
                    }
                    GradKind::Path { focus } => {
                        let fx = focus[0] + (1.0 - focus[0] - focus[2]) / 2.0;
                        let fy = focus[1] + (1.0 - focus[1] - focus[3]) / 2.0;
                        let cxp = bx + fx * bw;
                        let cyp = by + fy * bh;
                        let rad = [(bx, by), (bx + bw, by), (bx, by + bh), (bx + bw, by + bh)]
                            .iter()
                            .map(|(x, y)| ((x - cxp).powi(2) + (y - cyp).powi(2)).sqrt())
                            .fold(0.0f32, f32::max);
                        RadialGradient::new(
                            Point::from_xy(cxp, cyp),
                            0.0,
                            Point::from_xy(cxp, cyp),
                            rad.max(1.0),
                            gs,
                            SpreadMode::Pad,
                            Transform::identity(),
                        )
                    }
                };
                match shader {
                    Some(s) => paint.shader = s,
                    None => paint.set_color(stops[0].1.to_skia()),
                }
            }
            Fill::Image { part, crop, alpha, tile, recolor } => {
                let Some(img) = self.image(pkg, part, recolor) else { return };
                let (iw, ih) = (img.width() as f32, img.height() as f32);
                let img = img.clone();
                let vis_w = (1.0 - crop[0] - crop[2]).max(1e-4);
                let vis_h = (1.0 - crop[1] - crop[3]).max(1e-4);
                let full_w = bw / vis_w;
                let full_h = bh / vis_h;
                let ox = bx - crop[0] * full_w;
                let oy = by - crop[1] * full_h;
                let st = Transform::from_row(full_w / iw, 0.0, 0.0, full_h / ih, ox, oy);
                // tiles: image at 96 dpi (9525 EMU per pixel) scaled by sx/sy
                let st = match tile {
                    Some([tx, ty, sx, sy]) => Transform::from_row(9525.0 * sx, 0.0, 0.0, 9525.0 * sy, bx + tx, by + ty),
                    None => st,
                };
                let shader = Pattern::new(
                    img.as_ref(),
                    if tile.is_some() { SpreadMode::Repeat } else { SpreadMode::Pad },
                    FilterQuality::Bicubic,
                    alpha * opacity,
                    st,
                );
                let mut p = Paint { anti_alias: true, shader, ..Default::default() };
                p.blend_mode = tiny_skia::BlendMode::SourceOver;
                pm.fill_path(path, &p, FillRule::EvenOdd, xf, None);
                return;
            }
        }
        pm.fill_path(path, &paint, FillRule::EvenOdd, xf, None);
        let _: Option<Shader> = None;
    }

    fn stroke_path(&mut self, pkg: &Package, path: &Path, line: &Line, bounds: (f32, f32, f32, f32), xf: Transform, pm: &mut Pixmap) {
        let _ = pkg;
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        match &line.fill {
            Fill::Solid(c) => paint.set_color(c.to_skia()),
            Fill::Pattern { fg, .. } => paint.set_color(fg.to_skia()),
            Fill::Grad { stops, kind } => {
                let (bx, by, bw, bh) = bounds;
                let pb = path.bounds();
                let (bx, by, bw, bh) = if bw > 0.0 && bh > 0.0 { (bx, by, bw, bh) } else { (pb.left(), pb.top(), pb.width().max(1.0), pb.height().max(1.0)) };
                let gs: Vec<GradientStop> = stops.iter().map(|(p, c)| GradientStop::new(*p, c.to_skia())).collect();
                let angle = match kind { GradKind::Linear { angle, .. } => *angle, _ => 0.0 };
                let r = angle.to_radians();
                let (c, s) = (r.cos(), r.sin());
                let l = (bw * c.abs() + bh * s.abs()) / 2.0;
                let (cx, cy) = (bx + bw / 2.0, by + bh / 2.0);
                match LinearGradient::new(Point::from_xy(cx - c * l, cy - s * l), Point::from_xy(cx + c * l, cy + s * l), gs, SpreadMode::Pad, Transform::identity()) {
                    Some(sh) => paint.shader = sh,
                    None => paint.set_color(stops[stops.len() - 1].1.to_skia()),
                }
            }
            _ => return,
        }
        // keep lines visible at small scales (PowerPoint draws at least 1 device pixel)
        let sc = (xf.sx * xf.sx + xf.ky * xf.ky).sqrt();
        let width = line.width.max(1.0 / sc.max(1e-9) * 0.75);
        let mut stroke = Stroke { width, line_cap: line.cap, line_join: line.join, miter_limit: 8.0, ..Default::default() };
        if let Some(d) = &line.dash {
            let arr: Vec<f32> = d.iter().map(|v| v * width).collect();
            stroke.dash = StrokeDash::new(arr, 0.0);
        }
        // shorten the path for arrowheads would be ideal; draw the line then the heads
        pm.stroke_path(path, &paint, &stroke, xf, None);

        let pts = path.points();
        if pts.len() >= 2 {
            if let Some((t, w, l)) = &line.head {
                draw_arrow(pm, &paint, t, *w, *l, pts[0], pts[1], width, xf);
            }
            if let Some((t, w, l)) = &line.tail {
                let n = pts.len();
                draw_arrow(pm, &paint, t, *w, *l, pts[n - 1], pts[n - 2], width, xf);
            }
        }
    }

    // ---------------------------------------------------------- graphic frames

    fn draw_frame<'a>(&mut self, pkg: &Package, ctx: &mut Ctx<'a>, f: Node<'a, 'a>, part: Part, xf: Transform, pm: &mut Pixmap) {
        let Some(xfrm) = el(f, "xfrm").and_then(parse_xfrm) else { return };
        let Some(gd) = path_el(f, &["graphic", "graphicData"]) else { return };
        let uri = gd.attribute("uri").unwrap_or("");
        if let Some(tbl) = el(gd, "tbl") {
            self.draw_table(pkg, ctx, tbl, &xfrm, xf, pm);
        } else if uri.ends_with("/chart") {
            if let Some(c) = el(gd, "chart") {
                if let Some(rel) = r_id(c).and_then(|id| ctx.rels(part).get(id)) {
                    let target = rel.target.clone();
                    crate::chart::draw_chart(self, pkg, &ctx.cc, &ctx.fonts, &target, (xfrm.x, xfrm.y, xfrm.w, xfrm.h), xf, pm);
                }
            }
        } else if uri.ends_with("/diagram") {
            self.draw_diagram(pkg, ctx, gd, part, &xfrm, xf, pm);
        } else {
            // OLE objects etc: draw a fallback picture if one is present
            if let Some(pic) = gd.descendants().find(|n| n.tag_name().name() == "pic") {
                self.draw_sp(pkg, ctx, pic, part, xf, pm);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_diagram<'a>(&mut self, pkg: &Package, ctx: &mut Ctx<'a>, gd: Node<'a, 'a>, part: Part, xfrm: &Xfrm, xf: Transform, pm: &mut Pixmap) {
        let Some(rel_ids) = el(gd, "relIds") else { return };
        let rels = ctx.rels(part).clone();
        let Some(dm) = r_attr(rel_ids, "dm").and_then(|id| rels.get(id)) else { return };
        // data model points at the drawing via dsp:dataModelExt relId
        let Some(dm_xml) = pkg.text(&dm.target) else { return };
        let drawing_part = Document::parse(&dm_xml).ok().and_then(|d| {
            d.descendants().find(|n| n.tag_name().name() == "dataModelExt").and_then(|n| n.attribute("relId")).and_then(|id| rels.get(id)).map(|r| r.target.clone())
        });
        let drawing_part = drawing_part.or_else(|| rels.values().find(|r| r.rtype == "diagramDrawing").map(|r| r.target.clone()));
        let Some(dp) = drawing_part else { return };
        let Some(dxml) = pkg.text(&dp) else { return };
        let Ok(ddoc) = Document::parse(&dxml) else { return };
        let Some(tree) = ddoc.descendants().find(|n| n.tag_name().name() == "spTree") else { return };
        let drels = pkg.rels(&dp);
        let saved = std::mem::replace(&mut ctx.diagram_rels, drels);
        // diagram drawing coordinates are relative to the frame
        let t = xf.pre_translate(xfrm.x, xfrm.y);
        // SAFETY of lifetimes: ddoc lives for this scope only; use a dedicated context copy
        let mut sub = Ctx {
            cc: ctx.cc.clone(),
            fonts: ctx.fonts.clone(),
            theme: ctx.theme,
            master: ctx.master,
            layout: None,
            default_text: ctx.default_text,
            table_styles: ctx.table_styles,
            rels: HashMap::new(),
            diagram_rels: ctx.diagram_rels.clone(),
            slide_num: ctx.slide_num,
            group_fill: None,
        };
        let _ = &mut sub;
        self.draw_diagram_tree(pkg, &mut sub, tree, t, pm);
        ctx.diagram_rels = saved;
    }

    fn draw_diagram_tree<'b>(&mut self, pkg: &Package, ctx: &mut Ctx<'b>, tree: Node<'b, 'b>, xf: Transform, pm: &mut Pixmap) {
        for c in tree.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "sp" => {
                    // dsp:txXfrm gives a separate text box
                    self.draw_sp_diagram(pkg, ctx, c, xf, pm);
                }
                "grpSp" => self.draw_group(pkg, ctx, c, Part::Diagram, xf, pm),
                _ => {}
            }
        }
    }

    fn draw_sp_diagram<'b>(&mut self, pkg: &Package, ctx: &mut Ctx<'b>, sp: Node<'b, 'b>, xf: Transform, pm: &mut Pixmap) {
        let tx_xfrm = el(sp, "txXfrm").and_then(parse_xfrm);
        if tx_xfrm.is_none() {
            self.draw_sp(pkg, ctx, sp, Part::Diagram, xf, pm);
            return;
        }
        // draw shape without text, then text in txXfrm
        // (draw_sp would also draw the text in the shape rect; temporarily emulate by drawing geometry only)
        let tx = el(sp, "txBody");
        self.draw_sp_no_text(pkg, ctx, sp, xf, pm);
        if let (Some(tx), Some(tr)) = (tx, tx_xfrm) {
            let tctx = self.text_ctx(ctx, sp, None, &[], el(sp, "style"));
            let txf = xf.pre_concat(tr.text_transform());
            self.text.draw(&tctx, tx, (0.0, 0.0, tr.w, tr.h), txf, Some(pm));
        }
    }

    fn draw_sp_no_text<'b>(&mut self, pkg: &Package, ctx: &mut Ctx<'b>, sp: Node<'b, 'b>, xf: Transform, pm: &mut Pixmap) {
        // Build a shallow clone without txBody by drawing through draw_sp with a flag.
        self.skip_text = true;
        self.draw_sp(pkg, ctx, sp, Part::Diagram, xf, pm);
        self.skip_text = false;
    }
}

fn shade_fill(f: &Fill, mode: FillMode) -> Fill {
    let factor = match mode {
        FillMode::Darken => 0.6,
        FillMode::DarkenLess => 0.8,
        FillMode::Lighten => 1.4,
        FillMode::LightenLess => 1.2,
        _ => return f.clone(),
    };
    let adj = |c: &Rgba| {
        if factor > 1.0 {
            let t = factor - 1.0;
            Rgba { r: c.r + (1.0 - c.r) * t, g: c.g + (1.0 - c.g) * t, b: c.b + (1.0 - c.b) * t, a: c.a }
        } else {
            c.scale_rgb(factor)
        }
    };
    match f {
        Fill::Solid(c) => Fill::Solid(adj(c)),
        Fill::Grad { stops, kind } => Fill::Grad { stops: stops.iter().map(|(p, c)| (*p, adj(c))).collect(), kind: kind.clone() },
        o => o.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_arrow(pm: &mut Pixmap, paint: &Paint, kind: &str, wm: f32, lm: f32, tip: Point, prev: Point, lw: f32, xf: Transform) {
    let (dx, dy) = (tip.x - prev.x, tip.y - prev.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-6 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    // PowerPoint keeps arrowheads visible on thin lines (base width >= 1.5pt)
    let base_w = lw.max(19050.0);
    let hw = base_w * wm / 2.0;
    let hl = base_w * lm;
    let base = Point::from_xy(tip.x - ux * hl, tip.y - uy * hl);
    let mut pb = PathBuilder::new();
    match kind {
        "oval" => {
            if let Some(r) = Rect::from_xywh(tip.x - hw, tip.y - hw, hw * 2.0, hw * 2.0) {
                pb.push_oval(r);
            }
        }
        "diamond" => {
            pb.move_to(tip.x + ux * hl / 2.0, tip.y + uy * hl / 2.0);
            pb.line_to(tip.x + nx * hw, tip.y + ny * hw);
            pb.line_to(tip.x - ux * hl / 2.0, tip.y - uy * hl / 2.0);
            pb.line_to(tip.x - nx * hw, tip.y - ny * hw);
            pb.close();
        }
        "arrow" => {
            let mut pb2 = PathBuilder::new();
            pb2.move_to(base.x + nx * hw, base.y + ny * hw);
            pb2.line_to(tip.x, tip.y);
            pb2.line_to(base.x - nx * hw, base.y - ny * hw);
            if let Some(p) = pb2.finish() {
                let s = Stroke { width: lw, line_join: LineJoin::Miter, ..Default::default() };
                pm.stroke_path(&p, paint, &s, xf, None);
            }
            return;
        }
        "stealth" => {
            pb.move_to(tip.x, tip.y);
            pb.line_to(base.x + nx * hw, base.y + ny * hw);
            pb.line_to(tip.x - ux * hl * 0.6, tip.y - uy * hl * 0.6);
            pb.line_to(base.x - nx * hw, base.y - ny * hw);
            pb.close();
        }
        _ => {
            pb.move_to(tip.x, tip.y);
            pb.line_to(base.x + nx * hw, base.y + ny * hw);
            pb.line_to(base.x - nx * hw, base.y - ny * hw);
            pb.close();
        }
    }
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, paint, FillRule::Winding, xf, None);
    }
}

fn box_blur(pm: &mut Pixmap, sigma: f32) {
    let r = (sigma * 0.9).round().max(1.0) as usize;
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let data = pm.data_mut();
    let mut tmp = vec![0u8; data.len()];
    for _ in 0..3 {
        // horizontal
        for y in 0..h {
            for c in 0..4 {
                let mut acc: u32 = 0;
                let row = y * w * 4;
                for x in 0..=r.min(w - 1) {
                    acc += data[row + x * 4 + c] as u32;
                }
                for x in 0..w {
                    let cnt = (2 * r + 1) as u32;
                    tmp[row + x * 4 + c] = (acc / cnt) as u8;
                    let add = x + r + 1;
                    if add < w {
                        acc += data[row + add * 4 + c] as u32;
                    }
                    if x >= r {
                        acc -= data[row + (x - r) * 4 + c] as u32;
                    }
                }
            }
        }
        // vertical
        for x in 0..w {
            for c in 0..4 {
                let mut acc: u32 = 0;
                for y in 0..=r.min(h - 1) {
                    acc += tmp[(y * w + x) * 4 + c] as u32;
                }
                for y in 0..h {
                    let cnt = (2 * r + 1) as u32;
                    data[(y * w + x) * 4 + c] = (acc / cnt) as u8;
                    let add = y + r + 1;
                    if add < h {
                        acc += tmp[(add * w + x) * 4 + c] as u32;
                    }
                    if y >= r {
                        acc -= tmp[((y - r) * w + x) * 4 + c] as u32;
                    }
                }
            }
        }
    }
}

pub fn decode_image(bytes: &[u8]) -> Option<Pixmap> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut data = img.into_raw();
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
        px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
        px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
    }
    Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(w, h)?)
}

// ---------------------------------------------------------------- tables

#[derive(Clone, Default)]
struct CellStyle {
    fill: Option<Fill>,
    bold: Option<bool>,
    color: Option<Rgba>,
    // left, right, top, bottom
    borders: [Option<Option<Line>>; 4],
}

impl Renderer {
    fn draw_table<'a>(&mut self, pkg: &Package, ctx: &mut Ctx<'a>, tbl: Node<'a, 'a>, xfrm: &Xfrm, xf: Transform, pm: &mut Pixmap) {
        let grid: Vec<f32> = el(tbl, "tblGrid")
            .map(|g| g.children().filter(|c| c.is_element()).map(|c| attr_f(c, "w").unwrap_or(0.0)).collect())
            .unwrap_or_default();
        let rows: Vec<Node> = tbl.children().filter(|c| c.is_element() && c.tag_name().name() == "tr").collect();
        if grid.is_empty() || rows.is_empty() {
            return;
        }
        let tpr = el(tbl, "tblPr");
        let flag = |a: &str| is_true(tpr.and_then(|p| p.attribute(a)));
        let (first_row, first_col, last_row, last_col, band_row, band_col) =
            (flag("firstRow"), flag("firstCol"), flag("lastRow"), flag("lastCol"), flag("bandRow"), flag("bandCol"));

        // table style
        let style_id = tpr.and_then(|p| el(p, "tableStyleId")).and_then(|n| n.text()).map(|s| s.trim().to_string());
        let builtin = Document::parse(MEDIUM_STYLE_2_ACCENT_1).ok();
        let mut tstyle: Option<Node> = tpr.and_then(|p| el(p, "tableStyle"));
        if tstyle.is_none() {
            if let Some(id) = &style_id {
                tstyle = ctx
                    .table_styles
                    .and_then(|ts| ts.children().find(|c| c.is_element() && c.attribute("styleId") == Some(id.as_str())));
                if tstyle.is_none() && id == "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" {
                    tstyle = builtin.as_ref().map(|d| d.root_element());
                }
            }
        }

        let nrows = rows.len();
        let ncols = grid.len();
        let mut col_x = vec![0.0f32; ncols + 1];
        for i in 0..ncols {
            col_x[i + 1] = col_x[i] + grid[i];
        }

        // per cell style
        let cell_style = |r: usize, c: usize, ctx: &Ctx| -> CellStyle {
            let mut cs = CellStyle::default();
            let Some(ts) = tstyle else { return cs };
            let body_r = if first_row { r as i64 - 1 } else { r as i64 };
            let body_c = if first_col { c as i64 - 1 } else { c as i64 };
            let mut parts: Vec<(&str, u8)> = vec![("wholeTbl", 0)];
            if band_row && body_r >= 0 && !(last_row && r == nrows - 1) {
                parts.push((if body_r % 2 == 0 { "band1H" } else { "band2H" }, 1));
            }
            if band_col && body_c >= 0 && !(last_col && c == ncols - 1) {
                parts.push((if body_c % 2 == 0 { "band1V" } else { "band2V" }, 2));
            }
            if last_col && c == ncols - 1 {
                parts.push(("lastCol", 2));
            }
            if first_col && c == 0 {
                parts.push(("firstCol", 2));
            }
            if last_row && r == nrows - 1 {
                parts.push(("lastRow", 1));
            }
            if first_row && r == 0 {
                parts.push(("firstRow", 1));
            }
            for (pname, region) in parts {
                let Some(p) = el(ts, pname) else { continue };
                if let Some(tcs) = el(p, "tcStyle") {
                    if let Some(f) = el(tcs, "fill") {
                        if let Some(fl) = parse_fill_in(f, ctx, Part::Slide, None) {
                            cs.fill = Some(fl);
                        }
                    } else if let Some(fr) = el(tcs, "fillRef") {
                        let idx = fr.attribute("idx").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                        let c = color::child_color(fr, &ctx.cc, None);
                        cs.fill = ctx.fmt_scheme_item("fillStyleLst", idx).and_then(|n| parse_fill_el(n, ctx, Part::Slide, c));
                    }
                    if let Some(b) = el(tcs, "tcBdr") {
                        // edge names inside this region
                        let (top, bottom, left, right) = match region {
                            0 => (
                                if r == 0 { "top" } else { "insideH" },
                                if r == nrows - 1 { "bottom" } else { "insideH" },
                                if c == 0 { "left" } else { "insideV" },
                                if c == ncols - 1 { "right" } else { "insideV" },
                            ),
                            1 => ("top", "bottom", if c == 0 { "left" } else { "insideV" }, if c == ncols - 1 { "right" } else { "insideV" }),
                            _ => (if r == 0 { "top" } else { "insideH" }, if r == nrows - 1 { "bottom" } else { "insideH" }, "left", "right"),
                        };
                        for (i, name) in [left, right, top, bottom].iter().enumerate() {
                            if let Some(e) = el(b, name) {
                                let ln = el(e, "ln").and_then(|ln| parse_line(&[ln], None, ctx, Part::Slide));
                                let ln = ln.or_else(|| {
                                    el(e, "lnRef").and_then(|lr| {
                                        let idx = lr.attribute("idx").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                                        let c = color::child_color(lr, &ctx.cc, None);
                                        ctx.fmt_scheme_item("lnStyleLst", idx).and_then(|n| parse_line(&[], Some((n, c)), ctx, Part::Slide))
                                    })
                                });
                                cs.borders[i] = Some(ln);
                            }
                        }
                    }
                }
                if let Some(tx) = el(p, "tcTxStyle") {
                    match tx.attribute("b") {
                        Some("on") => cs.bold = Some(true),
                        Some("off") => cs.bold = Some(false),
                        _ => {}
                    }
                    if let Some(c) = tx.children().filter(|c| c.is_element() && c.tag_name().name() != "fontRef" && c.tag_name().name() != "font").find_map(|c| color::parse_color(c, &ctx.cc, None)) {
                        cs.color = Some(c);
                    } else if let Some(c) = el(tx, "fontRef").and_then(|f| color::child_color(f, &ctx.cc, None)) {
                        cs.color = Some(c);
                    }
                }
            }
            cs
        };

        struct CellInfo<'a> {
            r: usize,
            c: usize,
            rs: usize,
            cs: usize,
            tc: Node<'a, 'a>,
            style: CellStyle,
        }
        let mut cells: Vec<CellInfo> = Vec::new();
        let mut row_h: Vec<f32> = rows.iter().map(|r| attr_f(*r, "h").unwrap_or(0.0)).collect();
        for (ri, tr) in rows.iter().enumerate() {
            let mut ci = 0;
            for tc in tr.children().filter(|c| c.is_element() && c.tag_name().name() == "tc") {
                if ci >= ncols {
                    break;
                }
                let skip = is_true(tc.attribute("hMerge")) || is_true(tc.attribute("vMerge"));
                let gs = tc.attribute("gridSpan").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
                let rs = tc.attribute("rowSpan").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
                if !skip {
                    cells.push(CellInfo { r: ri, c: ci, rs, cs: gs.min(ncols - ci), tc, style: cell_style(ri, ci, ctx) });
                }
                ci += 1;
            }
        }


        // grow rows to fit text (single-row cells only)
        for cell in cells.iter().filter(|c| c.rs == 1) {
            let (tctx, tx) = (cell_tctx(ctx, cell.tc, &cell.style), el(cell.tc, "txBody"));
            if let Some(tx) = tx {
                let w = col_x[cell.c + cell.cs] - col_x[cell.c];
                let need = self.text.draw(&tctx, tx, (0.0, 0.0, w, row_h[cell.r]), Transform::identity(), None);
                if need > row_h[cell.r] {
                    row_h[cell.r] = need;
                }
            }
        }
        let mut row_y = vec![0.0f32; nrows + 1];
        for i in 0..nrows {
            row_y[i + 1] = row_y[i] + row_h[i];
        }

        let txf = xf.pre_translate(xfrm.x, xfrm.y);
        let rect_of = |c: &CellInfo| {
            let x0 = col_x[c.c];
            let x1 = col_x[(c.c + c.cs).min(ncols)];
            let y0 = row_y[c.r];
            let y1 = row_y[(c.r + c.rs).min(nrows)];
            (x0, y0, x1, y1)
        };

        // fills
        for cell in &cells {
            let (x0, y0, x1, y1) = rect_of(cell);
            let tcpr = el(cell.tc, "tcPr");
            let mut fill = tcpr.and_then(|p| parse_fill_in(p, ctx, Part::Slide, None));
            if fill.is_none() {
                fill = cell.style.fill.clone();
            }
            if let (Some(f), Some(r)) = (fill, Rect::from_ltrb(x0, y0, x1, y1)) {
                let path = PathBuilder::from_rect(r);
                self.fill_path(pkg, &path, &f, (x0, y0, x1 - x0, y1 - y0), txf, pm, 1.0);
            }
        }
        // text
        for cell in &cells {
            let (x0, y0, x1, y1) = rect_of(cell);
            let (tctx, tx) = (cell_tctx(ctx, cell.tc, &cell.style), el(cell.tc, "txBody"));
            if let Some(tx) = tx {
                self.text.draw(&tctx, tx, (0.0, 0.0, x1 - x0, y1 - y0), txf.pre_translate(x0, y0), Some(pm));
            }
        }
        // borders
        for cell in &cells {
            let (x0, y0, x1, y1) = rect_of(cell);
            let tcpr = el(cell.tc, "tcPr");
            let edges = [("lnL", (x0, y0, x0, y1)), ("lnR", (x1, y0, x1, y1)), ("lnT", (x0, y0, x1, y0)), ("lnB", (x0, y1, x1, y1))];
            for (i, (name, (ax, ay, bx, by))) in edges.iter().enumerate() {
                let explicit = tcpr.and_then(|p| el(p, name));
                let line = match explicit {
                    Some(ln) => parse_line(&[ln], None, ctx, Part::Slide),
                    None => cell.style.borders[i].clone().flatten(),
                };
                if let Some(l) = line {
                    let mut pb = PathBuilder::new();
                    pb.move_to(*ax, *ay);
                    pb.line_to(*bx, *by);
                    if let Some(p) = pb.finish() {
                        let l2 = Line { head: None, tail: None, cap: LineCap::Square, ..l };
                        self.stroke_path(pkg, &p, &l2, (0.0, 0.0, 0.0, 0.0), txf, pm);
                    }
                }
            }
        }
    }
}

fn cell_tctx<'a, 'c>(ctx: &'c Ctx<'a>, tc: Node<'a, 'a>, style: &CellStyle) -> TextCtx<'a, 'c> {
    let tcpr = el(tc, "tcPr");
    let m = |a: &str, d: f32| tcpr.and_then(|p| attr_f(p, a)).unwrap_or(d);
    let mut lst = Vec::new();
    let mut own_lst = false;
    if let Some(l) = el(tc, "txBody").and_then(|t| el(t, "lstStyle")) {
        lst.push(l);
        own_lst = true;
    }
    if let Some(d) = ctx.default_text {
        lst.push(d);
    }
    if let Some(s) = ctx.master_tx_style("otherStyle") {
        lst.push(s);
    }
    TextCtx {
        lst,
        body: vec![],
        font_ref_color: None,
        font_ref_major: None,
        cc: &ctx.cc,
        fonts: &ctx.fonts,
        slide_num: ctx.slide_num,
        force_bold: style.bold,
        force_color: style.color,
        insets: Some([m("marL", 91440.0), m("marT", 45720.0), m("marR", 91440.0), m("marB", 45720.0)]),
        anchor: Some(tcpr.and_then(|p| p.attribute("anchor")).unwrap_or("t").to_string()),
        own_lst,
    }
}
