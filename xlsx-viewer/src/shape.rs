//! DrawingML shapes (sp / cxnSp / grpSp): preset & custom geometry, fill/line
//! (explicit or from the theme style matrix), text bodies.

use crate::chart::{color_of, Anchor, PicRef, ThemeColors};
use crate::xml::Node;
use eframe::egui::{
    self, epaint::TextShape, text::LayoutJob, Align, Color32, FontFamily, FontId, Mesh, Painter,
    Pos2, Rect, Shape, Stroke, TextFormat, Vec2,
};
use std::f32::consts::PI;

// ============================================================== model

#[derive(Clone, Debug)]
pub enum Cmd {
    Move(f32, f32),
    Line(f32, f32),
    Cubic([(f32, f32); 3]),
    Quad([(f32, f32); 2]),
    Arc { wr: f32, hr: f32, st: f32, sw: f32 },
    Close,
}

#[derive(Clone, Debug)]
pub struct CPath {
    pub w: f32,
    pub h: f32,
    pub cmds: Vec<Cmd>,
    pub fill: bool,
    pub stroke: bool,
}

#[derive(Clone, Debug)]
pub enum Geom {
    Preset(String, Vec<(String, f32)>),
    Custom(Vec<CPath>),
}

#[derive(Clone, Debug)]
pub struct LineSt {
    pub color: Color32,
    pub width_pt: f32,
    pub dash: String,
    pub head: Option<(String, String, String)>, // type, w, len
    pub tail: Option<(String, String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct TRun {
    pub text: String,
    pub size: Option<f32>,
    pub bold: Option<bool>,
    pub italic: bool,
    pub color: Option<Color32>,
    pub font: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Para {
    pub align: String,
    pub runs: Vec<TRun>,
    pub end_size: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub anchor: String,
    pub ins: [f32; 4], // l t r b, EMU
    pub wrap: bool,
    pub vert: bool,
    pub default_color: Option<Color32>,
    pub anchor_ctr: bool,
}

#[derive(Clone, Debug)]
pub struct Leaf {
    /// sub-rectangle of the anchor box, as fractions
    pub frac: [f32; 4],
    pub rot: f32, // degrees, clockwise
    pub flip_h: bool,
    pub flip_v: bool,
    pub geom: Geom,
    pub fill: Option<Color32>,
    pub line: Option<LineSt>,
    pub paras: Vec<Para>,
    pub body: Body,
}

#[derive(Clone, Debug)]
pub struct ShapeObj {
    pub z: usize,
    pub anchor: Anchor,
    pub leaves: Vec<Leaf>,
}

pub struct ThemeFonts {
    pub minor: String,
    pub major: String,
    pub minor_ea: String,
    pub major_ea: String,
}

// ============================================================== parsing

/// Maps child coordinates (EMU) into fractions of the anchor box.
#[derive(Clone, Copy)]
struct Map {
    sx: f64,
    ox: f64,
    sy: f64,
    oy: f64,
}

impl Map {
    fn apply(&self, x: f64, y: f64) -> (f32, f32) {
        ((x * self.sx + self.ox) as f32, (y * self.sy + self.oy) as f32)
    }
}

fn xfrm_of(n: &Node) -> Option<&Node> {
    n.get("spPr/xfrm").or_else(|| n.get("grpSpPr/xfrm"))
}

fn off_ext(x: &Node) -> Option<(f64, f64, f64, f64)> {
    let o = x.child("off")?;
    let e = x.child("ext")?;
    let g = |n: &Node, k: &str| n.attr(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    Some((g(o, "x"), g(o, "y"), g(e, "cx"), g(e, "cy")))
}

/// Element to use when wrapped in mc:AlternateContent.
fn unwrap_alt(n: &Node) -> Option<&Node> {
    if n.name != "AlternateContent" {
        return Some(n);
    }
    let branch = n.child("Fallback").filter(|f| !f.children.is_empty()).or_else(|| n.child("Choice"))?;
    branch.children.first()
}

pub struct Collected {
    pub leaves: Vec<Leaf>,
    pub pics: Vec<PicRef>,
    pub unsupported: bool,
}

/// Parse the content element of an anchor (sp, cxnSp, grpSp, pic).
pub fn collect(el: &Node, theme: &ThemeColors) -> Collected {
    let mut c = Collected { leaves: vec![], pics: vec![], unsupported: false };
    let map = Map { sx: 1.0, ox: 0.0, sy: 1.0, oy: 0.0 };
    walk(el, None, map, theme, &mut c);
    c
}

fn walk(el: &Node, frame: Option<Map>, map: Map, theme: &ThemeColors, out: &mut Collected) {
    let Some(el) = unwrap_alt(el) else { return };
    // box of this element as fractions of the anchor (top level: whole anchor)
    let frac = match (frame, xfrm_of(el).and_then(off_ext)) {
        (Some(m), Some((x, y, cx, cy))) => {
            let (x0, y0) = m.apply(x, y);
            let (x1, y1) = m.apply(x + cx, y + cy);
            [x0, y0, x1, y1]
        }
        _ => [0.0, 0.0, 1.0, 1.0],
    };
    let _ = map;
    let xf = xfrm_of(el);
    let rot = xf.and_then(|x| x.attr("rot")).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 60000.0;
    let flip_h = xf.and_then(|x| x.attr("flipH")).map(|v| v == "1" || v == "true").unwrap_or(false);
    let flip_v = xf.and_then(|x| x.attr("flipV")).map(|v| v == "1" || v == "true").unwrap_or(false);
    match el.name.as_str() {
        "grpSp" => {
            let gx = el.get("grpSpPr/xfrm");
            let ch = gx.and_then(|x| {
                let o = x.child("chOff")?;
                let e = x.child("chExt")?;
                let g = |n: &Node, k: &str| n.attr(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                Some((g(o, "x"), g(o, "y"), g(e, "cx").max(1.0), g(e, "cy").max(1.0)))
            });
            let Some((chx, chy, chw, chh)) = ch else {
                out.unsupported = true;
                return;
            };
            let w = (frac[2] - frac[0]) as f64;
            let h = (frac[3] - frac[1]) as f64;
            let inner = Map { sx: w / chw, ox: frac[0] as f64 - chx * w / chw, sy: h / chh, oy: frac[1] as f64 - chy * h / chh };
            for c in &el.children {
                if matches!(c.name.as_str(), "sp" | "cxnSp" | "grpSp" | "pic" | "AlternateContent" | "graphicFrame") {
                    walk(c, Some(inner), inner, theme, out);
                }
            }
        }
        "sp" | "cxnSp" => {
            if let Some(leaf) = parse_sp(el, frac, rot, flip_h, flip_v, theme) {
                out.leaves.push(leaf);
            }
        }
        "pic" => {
            if let Some(bf) = el.child("blipFill") {
                if let Some(embed) = bf.child("blip").and_then(|b| b.attr("embed")) {
                    let f = |k: &str| bf.child("srcRect").and_then(|r| r.attr(k)).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100000.0;
                    out.pics.push(PicRef {
                        embed: embed.to_string(),
                        crop: [f("l"), f("t"), f("r"), f("b")],
                        rot,
                        flip_h,
                        flip_v,
                        frac,
                    });
                }
            }
        }
        _ => out.unsupported = true,
    }
}

fn line_width_for_idx(idx: u32) -> f32 {
    match idx {
        0 => 0.0,
        1 => 0.5,
        2 => 1.0,
        _ => 1.5,
    }
}

fn parse_sp(el: &Node, frac: [f32; 4], rot: f32, flip_h: bool, flip_v: bool, theme: &ThemeColors) -> Option<Leaf> {
    let sp = el.child("spPr");
    let style = el.child("style");
    // geometry
    let geom = if let Some(pg) = sp.and_then(|s| s.child("prstGeom")) {
        let mut av = Vec::new();
        if let Some(l) = pg.child("avLst") {
            for gd in l.children("gd") {
                if let (Some(n), Some(f)) = (gd.attr("name"), gd.attr("fmla")) {
                    if let Some(v) = f.strip_prefix("val ").and_then(|v| v.trim().parse::<f32>().ok()) {
                        av.push((n.to_string(), v));
                    }
                }
            }
        }
        Geom::Preset(pg.attr("prst").unwrap_or("rect").to_string(), av)
    } else if let Some(cg) = sp.and_then(|s| s.child("custGeom")) {
        let mut paths = Vec::new();
        if let Some(pl) = cg.child("pathLst") {
            for p in pl.children("path") {
                let num = |n: &Node, k: &str| n.attr(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
                let pt = |n: &Node| (num(n, "x"), num(n, "y"));
                let mut cmds = Vec::new();
                for c in &p.children {
                    let pts: Vec<(f32, f32)> = c.children("pt").map(pt).collect();
                    match c.name.as_str() {
                        "moveTo" if !pts.is_empty() => cmds.push(Cmd::Move(pts[0].0, pts[0].1)),
                        "lnTo" if !pts.is_empty() => cmds.push(Cmd::Line(pts[0].0, pts[0].1)),
                        "cubicBezTo" if pts.len() == 3 => cmds.push(Cmd::Cubic([pts[0], pts[1], pts[2]])),
                        "quadBezTo" if pts.len() == 2 => cmds.push(Cmd::Quad([pts[0], pts[1]])),
                        "arcTo" => cmds.push(Cmd::Arc {
                            wr: num(c, "wR"),
                            hr: num(c, "hR"),
                            st: num(c, "stAng") / 60000.0,
                            sw: num(c, "swAng") / 60000.0,
                        }),
                        "close" => cmds.push(Cmd::Close),
                        _ => {}
                    }
                }
                paths.push(CPath {
                    w: p.attr("w").and_then(|v| v.parse().ok()).unwrap_or(0.0),
                    h: p.attr("h").and_then(|v| v.parse().ok()).unwrap_or(0.0),
                    cmds,
                    fill: p.attr("fill") != Some("none"),
                    stroke: p.attr("stroke") != Some("0") && p.attr("stroke") != Some("false"),
                });
            }
        }
        Geom::Custom(paths)
    } else {
        Geom::Preset("rect".into(), vec![])
    };

    // fill: explicit spPr, else style fillRef
    let ref_color = |name: &str| -> Option<(u32, Option<Color32>)> {
        let r = style?.child(name)?;
        let idx = r.attr("idx").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        Some((idx, color_of(r, theme)))
    };
    let fill = match sp {
        Some(s) if s.child("noFill").is_some() => None,
        Some(s) if s.child("solidFill").is_some() => color_of(s.child("solidFill").unwrap(), theme),
        Some(s) if s.child("gradFill").is_some() => s.get("gradFill/gsLst/gs").and_then(|g| color_of(g, theme)),
        Some(s) if s.child("pattFill").is_some() => s.get("pattFill/fgClr").and_then(|g| color_of(g, theme)),
        _ => match ref_color("fillRef") {
            Some((idx, c)) if idx > 0 => c,
            _ => None,
        },
    };
    let is_line_shape = el.name == "cxnSp"
        || matches!(&geom, Geom::Preset(p, _) if p == "line" || p.contains("Connector"));
    let fill = if is_line_shape { None } else { fill };

    // line
    let ln = sp.and_then(|s| s.child("ln"));
    let (ref_idx, ref_col) = ref_color("lnRef").unwrap_or((0, None));
    let line_color = match ln {
        Some(l) if l.child("noFill").is_some() => None,
        Some(l) if l.child("solidFill").is_some() => color_of(l.child("solidFill").unwrap(), theme),
        Some(l) if l.child("gradFill").is_some() => l.get("gradFill/gsLst/gs").and_then(|g| color_of(g, theme)),
        _ => if ref_idx > 0 { ref_col } else { None },
    };
    let line = line_color.map(|color| {
        let w = ln
            .and_then(|l| l.attr("w"))
            .and_then(|v| v.parse::<f32>().ok())
            .map(|w| w / 12700.0)
            .unwrap_or(if ref_idx > 0 { line_width_for_idx(ref_idx) } else { 0.75 });
        let end = |n: &str| {
            ln.and_then(|l| l.child(n)).and_then(|e| {
                let t = e.attr("type").unwrap_or("none");
                if t == "none" {
                    None
                } else {
                    Some((t.to_string(), e.attr("w").unwrap_or("med").to_string(), e.attr("len").unwrap_or("med").to_string()))
                }
            })
        };
        LineSt {
            color,
            width_pt: w,
            dash: ln.and_then(|l| l.child("prstDash")).and_then(|d| d.val()).unwrap_or("solid").to_string(),
            head: end("headEnd"),
            tail: end("tailEnd"),
        }
    });

    // text
    let font_color = style.and_then(|s| s.child("fontRef")).and_then(|f| color_of(f, theme));
    let mut paras = Vec::new();
    let tx = el.child("txBody");
    let bp = tx.and_then(|t| t.child("bodyPr"));
    if let Some(tb) = tx {
        let lst_size = tb
            .get("lstStyle/lvl1pPr/defRPr")
            .and_then(|d| d.attr("sz"))
            .and_then(|v| v.parse::<f32>().ok())
            .map(|v| v / 100.0);
        for p in tb.children("p") {
            let mut para = Para {
                align: p.child("pPr").and_then(|pp| pp.attr("algn")).unwrap_or("l").to_string(),
                end_size: p.child("endParaRPr").and_then(|e| e.attr("sz")).and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0).or(lst_size),
                runs: vec![],
            };
            for r in &p.children {
                let (text, rpr) = match r.name.as_str() {
                    "r" | "fld" => (r.child("t").map(|t| t.text.clone()).unwrap_or_default(), r.child("rPr")),
                    "br" => ("\n".to_string(), r.child("rPr")),
                    _ => continue,
                };
                let mut run = TRun { text, size: lst_size, ..Default::default() };
                if let Some(rp) = rpr {
                    run.size = rp.attr("sz").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0).or(lst_size);
                    run.bold = rp.attr("b").map(|v| v == "1" || v == "true");
                    run.italic = rp.attr("i").map(|v| v == "1" || v == "true").unwrap_or(false);
                    run.color = rp.child("solidFill").and_then(|f| color_of(f, theme));
                    run.font = rp
                        .child("ea")
                        .and_then(|f| f.attr("typeface"))
                        .or_else(|| rp.child("latin").and_then(|f| f.attr("typeface")))
                        .map(|s| s.to_string());
                }
                para.runs.push(run);
            }
            paras.push(para);
        }
    }
    let emu = |k: &str, d: f32| bp.and_then(|b| b.attr(k)).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
    let body = Body {
        anchor: bp.and_then(|b| b.attr("anchor")).unwrap_or("t").to_string(),
        ins: [emu("lIns", 91440.0), emu("tIns", 45720.0), emu("rIns", 91440.0), emu("bIns", 45720.0)],
        wrap: bp.and_then(|b| b.attr("wrap")) != Some("none"),
        vert: matches!(bp.and_then(|b| b.attr("vert")), Some("vert") | Some("eaVert") | Some("wordArtVert") | Some("vert270")),
        default_color: font_color,
        anchor_ctr: bp.and_then(|b| b.attr("anchorCtr")) == Some("1"),
    };
    Some(Leaf { frac, rot, flip_h, flip_v, geom, fill, line, paras, body })
}

// ============================================================== geometry

/// One sub path in local pixel coordinates.
struct Sub {
    pts: Vec<Pos2>,
    closed: bool,
    fill: bool,
    stroke: bool,
    /// brightness adjustment for 3-D-ish faces (1.0 = unchanged)
    shade: f32,
}

fn ellipse_pts(cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            Pos2::new(cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

fn poly(pts: &[(f32, f32)]) -> Sub {
    Sub { pts: pts.iter().map(|p| Pos2::new(p.0, p.1)).collect(), closed: true, fill: true, stroke: true, shade: 1.0 }
}

fn round_rect(w: f32, h: f32, r: f32) -> Vec<Pos2> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut v = Vec::new();
    v.extend(ellipse_pts(w - r, r, r, r, -90.0, 0.0, 8));
    v.extend(ellipse_pts(w - r, h - r, r, r, 0.0, 90.0, 8));
    v.extend(ellipse_pts(r, h - r, r, r, 90.0, 180.0, 8));
    v.extend(ellipse_pts(r, r, r, r, 180.0, 270.0, 8));
    v
}

fn star(w: f32, h: f32, n: usize, inner: f32) -> Sub {
    let mut pts = Vec::new();
    for i in 0..n * 2 {
        let a = (-90.0 + 180.0 / n as f32 * i as f32).to_radians();
        let r = if i % 2 == 0 { 1.0 } else { inner };
        pts.push(Pos2::new(w / 2.0 + w / 2.0 * r * a.cos(), h / 2.0 + h / 2.0 * r * a.sin()));
    }
    Sub { pts, closed: true, fill: true, stroke: true, shade: 1.0 }
}

/// Insert a callout wedge pointing at `tip` into the outline `body` (closed).
fn with_wedge(body: Vec<Pos2>, tip: Pos2, c: Pos2) -> Vec<Pos2> {
    if body.len() < 3 {
        return body;
    }
    // body point nearest to the direction of the tip
    let dir = (tip - c).normalized();
    let mut best = 0;
    let mut best_d = f32::MIN;
    for (i, p) in body.iter().enumerate() {
        let d = (*p - c).normalized().dot(dir);
        if d > best_d {
            best_d = d;
            best = i;
        }
    }
    // if the tip lies inside the body, no wedge
    if (tip - c).length() <= (body[best] - c).length() {
        return body;
    }
    // base: two points either side along the outline
    let n = body.len();
    let perim: f32 = (0..n).map(|i| (body[(i + 1) % n] - body[i]).length()).sum();
    let half = perim * 0.06;
    let walk = |start: usize, fwd: bool| -> usize {
        let mut acc = 0.0;
        let mut i = start;
        loop {
            let j = if fwd { (i + 1) % n } else { (i + n - 1) % n };
            acc += (body[j] - body[i]).length();
            i = j;
            if acc >= half || i == start {
                return i;
            }
        }
    };
    let a = walk(best, false);
    let b = walk(best, true);
    let mut out = Vec::new();
    let mut i = b;
    // from b forward around to a, then tip
    loop {
        out.push(body[i]);
        if i == a {
            break;
        }
        i = (i + 1) % n;
    }
    out.push(tip);
    out
}

fn preset(name: &str, av: &[(String, f32)], w: f32, h: f32) -> Vec<Sub> {
    let adj = |k: &str, d: f32| av.iter().find(|(n, _)| n == k).map(|x| x.1).unwrap_or(d) / 100000.0;
    let ss = w.min(h);
    let rect = || poly(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
    let ell = || Sub { pts: ellipse_pts(w / 2.0, h / 2.0, w / 2.0, h / 2.0, 0.0, 360.0, 64), closed: true, fill: true, stroke: true, shade: 1.0 };
    let open = |pts: Vec<Pos2>| Sub { pts, closed: false, fill: false, stroke: true, shade: 1.0 };
    match name {
        "rect" | "flowChartProcess" | "textBox" | "frame" | "halfFrame" | "corner" | "snip1Rect" | "snip2SameRect" | "round1Rect" | "round2SameRect" => vec![rect()],
        "roundRect" | "flowChartAlternateProcess" => {
            let r = ss * adj("adj", 16667.0);
            vec![Sub { pts: round_rect(w, h, r), closed: true, fill: true, stroke: true, shade: 1.0 }]
        }
        "flowChartTerminator" => vec![Sub { pts: round_rect(w, h, h / 2.0), closed: true, fill: true, stroke: true, shade: 1.0 }],
        "ellipse" | "flowChartConnector" | "cloud" | "flowChartOr" | "flowChartSummingJunction" => vec![ell()],
        "donut" => {
            let t = ss * adj("adj", 25000.0);
            let mut s = vec![ell()];
            s.push(Sub { pts: ellipse_pts(w / 2.0, h / 2.0, w / 2.0 - t, h / 2.0 - t, 0.0, 360.0, 64), closed: true, fill: true, stroke: true, shade: -1.0 });
            s
        }
        "triangle" | "flowChartExtract" => {
            let x = w * adj("adj", 50000.0);
            vec![poly(&[(x, 0.0), (w, h), (0.0, h)])]
        }
        "flowChartMerge" => vec![poly(&[(0.0, 0.0), (w, 0.0), (w / 2.0, h)])],
        "rtTriangle" => vec![poly(&[(0.0, 0.0), (w, h), (0.0, h)])],
        "diamond" | "flowChartDecision" => vec![poly(&[(w / 2.0, 0.0), (w, h / 2.0), (w / 2.0, h), (0.0, h / 2.0)])],
        "parallelogram" | "flowChartInputOutput" => {
            let a = if name == "parallelogram" { ss * adj("adj", 25000.0) } else { w / 5.0 };
            vec![poly(&[(a, 0.0), (w, 0.0), (w - a, h), (0.0, h)])]
        }
        "trapezoid" | "flowChartManualOperation" => {
            let a = if name == "trapezoid" { ss * adj("adj", 25000.0) } else { w / 5.0 };
            if name == "trapezoid" {
                vec![poly(&[(a, 0.0), (w - a, 0.0), (w, h), (0.0, h)])]
            } else {
                vec![poly(&[(0.0, 0.0), (w, 0.0), (w - a, h), (a, h)])]
            }
        }
        "pentagon" => {
            // regular pentagon fitted to the box
            let pts: Vec<(f32, f32)> = (0..5)
                .map(|i| {
                    let a = (-90.0 + 72.0 * i as f32).to_radians();
                    (w / 2.0 + w / 2.0 * a.cos() / 0.951, h * (0.5 + 0.5 * a.sin()) / 0.9045 * 0.9045 + 0.0)
                })
                .map(|(x, y)| (x.clamp(0.0, w), y.clamp(0.0, h)))
                .collect();
            vec![poly(&pts)]
        }
        "hexagon" | "flowChartPreparation" => {
            let x1 = if name == "hexagon" { ss * adj("adj", 25000.0) } else { w / 5.0 };
            vec![poly(&[(x1, 0.0), (w - x1, 0.0), (w, h / 2.0), (w - x1, h), (x1, h), (0.0, h / 2.0)])]
        }
        "octagon" => {
            let x = ss * adj("adj", 29289.0);
            vec![poly(&[(x, 0.0), (w - x, 0.0), (w, x), (w, h - x), (w - x, h), (x, h), (0.0, h - x), (0.0, x)])]
        }
        "homePlate" | "flowChartOffpageConnector" => {
            if name == "homePlate" {
                let x1 = w - ss * adj("adj", 50000.0);
                vec![poly(&[(0.0, 0.0), (x1, 0.0), (w, h / 2.0), (x1, h), (0.0, h)])]
            } else {
                vec![poly(&[(0.0, 0.0), (w, 0.0), (w, h * 0.8), (w / 2.0, h), (0.0, h * 0.8)])]
            }
        }
        "chevron" => {
            let x1 = ss * adj("adj", 50000.0);
            vec![poly(&[(0.0, 0.0), (w - x1, 0.0), (w, h / 2.0), (w - x1, h), (0.0, h), (x1, h / 2.0)])]
        }
        "plus" | "mathPlus" => {
            let x = ss * adj("adj", 25000.0);
            vec![poly(&[
                (x, 0.0), (w - x, 0.0), (w - x, x), (w, x), (w, h - x), (w - x, h - x), (w - x, h), (x, h), (x, h - x), (0.0, h - x), (0.0, x), (x, x),
            ])]
        }
        "rightArrow" | "leftArrow" | "upArrow" | "downArrow" | "leftRightArrow" | "upDownArrow" | "notchedRightArrow" | "stripedRightArrow" => {
            let vertical = matches!(name, "upArrow" | "downArrow" | "upDownArrow");
            let (lw, lh) = if vertical { (h, w) } else { (w, h) };
            let a1 = adj("adj1", 50000.0);
            let a2 = adj("adj2", 50000.0);
            let y1 = lh / 2.0 - lh * a1 / 2.0;
            let y2 = lh / 2.0 + lh * a1 / 2.0;
            let head = ss * a2;
            let both = matches!(name, "leftRightArrow" | "upDownArrow");
            let mut pts: Vec<(f32, f32)> = if both {
                vec![(0.0, lh / 2.0), (head, 0.0), (head, y1), (lw - head, y1), (lw - head, 0.0), (lw, lh / 2.0), (lw - head, lh), (lw - head, y2), (head, y2), (head, lh)]
            } else {
                let hx = lw - head;
                vec![(0.0, y1), (hx, y1), (hx, 0.0), (lw, lh / 2.0), (hx, lh), (hx, y2), (0.0, y2)]
            };
            let reverse = matches!(name, "leftArrow" | "upArrow");
            if reverse {
                for p in &mut pts {
                    p.0 = lw - p.0;
                }
            }
            if vertical {
                for p in &mut pts {
                    *p = (p.1, p.0);
                }
            }
            vec![poly(&pts)]
        }
        "star4" => vec![star(w, h, 4, adj("adj", 12500.0) * 2.0)],
        "star5" => vec![star(w, h, 5, adj("adj", 19098.0) * 2.0)],
        "star6" => vec![star(w, h, 6, adj("adj", 28868.0) * 2.0)],
        "star7" => vec![star(w, h, 7, adj("adj", 34601.0) * 2.0)],
        "star8" => vec![star(w, h, 8, adj("adj", 37500.0) * 2.0)],
        "star10" => vec![star(w, h, 10, adj("adj", 42533.0) * 2.0)],
        "star12" => vec![star(w, h, 12, adj("adj", 37500.0) * 2.0)],
        "star16" => vec![star(w, h, 16, adj("adj", 37500.0) * 2.0)],
        "star24" | "star32" | "irregularSeal1" | "irregularSeal2" | "sun" => vec![star(w, h, 16, 0.75)],
        "wedgeRectCallout" | "wedgeRoundRectCallout" | "wedgeEllipseCallout" | "cloudCallout" => {
            let tip = Pos2::new(w / 2.0 + w * adj("adj1", -20833.0), h / 2.0 + h * adj("adj2", 62500.0));
            let body = match name {
                "wedgeRectCallout" => {
                    // densify the rectangle so the wedge base can sit anywhere
                    let mut v = Vec::new();
                    let n = 24;
                    for i in 0..n {
                        v.push(Pos2::new(w * i as f32 / n as f32, 0.0));
                    }
                    for i in 0..n {
                        v.push(Pos2::new(w, h * i as f32 / n as f32));
                    }
                    for i in 0..n {
                        v.push(Pos2::new(w - w * i as f32 / n as f32, h));
                    }
                    for i in 0..n {
                        v.push(Pos2::new(0.0, h - h * i as f32 / n as f32));
                    }
                    v
                }
                "wedgeRoundRectCallout" => round_rect(w, h, ss * adj("adj3", 16667.0)),
                _ => ellipse_pts(w / 2.0, h / 2.0, w / 2.0, h / 2.0, 0.0, 359.0, 72),
            };
            let mut out = vec![Sub { pts: with_wedge(body, tip, Pos2::new(w / 2.0, h / 2.0)), closed: true, fill: true, stroke: true, shade: 1.0 }];
            if name == "cloudCallout" {
                // two small bubbles toward the tip instead of a wedge
                out[0] = ell();
                for (k, r) in [(0.75f32, 0.06f32), (0.9, 0.035)] {
                    let c = Pos2::new(w / 2.0, h / 2.0) + (tip - Pos2::new(w / 2.0, h / 2.0)) * k;
                    out.push(Sub { pts: ellipse_pts(c.x, c.y, ss * r, ss * r, 0.0, 360.0, 24), closed: true, fill: true, stroke: true, shade: 1.0 });
                }
            }
            out
        }
        "can" | "flowChartMagneticDisk" => {
            let e = (ss * adj("adj", 25000.0)).min(h / 2.0);
            let mut body = vec![Pos2::new(0.0, e / 2.0)];
            body.extend(ellipse_pts(w / 2.0, h - e / 2.0, w / 2.0, e / 2.0, 180.0, 0.0, 32).into_iter().rev());
            body.push(Pos2::new(w, e / 2.0));
            let body = {
                let mut v = vec![Pos2::new(0.0, e / 2.0), Pos2::new(0.0, h - e / 2.0)];
                v.extend(ellipse_pts(w / 2.0, h - e / 2.0, w / 2.0, e / 2.0, 180.0, 0.0, 32));
                v.push(Pos2::new(w, e / 2.0));
                v.extend(ellipse_pts(w / 2.0, e / 2.0, w / 2.0, e / 2.0, 0.0, -180.0, 32));
                v
            };
            vec![
                Sub { pts: body, closed: true, fill: true, stroke: true, shade: 1.0 },
                Sub { pts: ellipse_pts(w / 2.0, e / 2.0, w / 2.0, e / 2.0, 0.0, 360.0, 48), closed: true, fill: true, stroke: true, shade: 1.2 },
            ]
        }
        "cube" => {
            let d = ss * adj("adj", 25000.0);
            vec![
                poly(&[(0.0, d), (w - d, d), (w - d, h), (0.0, h)]),
                Sub { shade: 1.2, ..poly(&[(0.0, d), (d, 0.0), (w, 0.0), (w - d, d)]) },
                Sub { shade: 0.8, ..poly(&[(w - d, d), (w, 0.0), (w, h - d), (w - d, h)]) },
            ]
        }
        "flowChartPredefinedProcess" => vec![
            rect(),
            open(vec![Pos2::new(w / 8.0, 0.0), Pos2::new(w / 8.0, h)]),
            open(vec![Pos2::new(w * 7.0 / 8.0, 0.0), Pos2::new(w * 7.0 / 8.0, h)]),
        ],
        "flowChartDocument" | "wave" => {
            let mut v = vec![Pos2::new(0.0, 0.0), Pos2::new(w, 0.0)];
            for i in 0..=32 {
                let t = 1.0 - i as f32 / 32.0;
                v.push(Pos2::new(w * t, h * 0.86 + h * 0.08 * (t * 2.0 * PI).sin()));
            }
            vec![Sub { pts: v, closed: true, fill: true, stroke: true, shade: 1.0 }]
        }
        "flowChartManualInput" => vec![poly(&[(0.0, h / 5.0), (w, 0.0), (w, h), (0.0, h)])],
        "flowChartPunchedCard" => vec![poly(&[(w / 5.0, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, h / 5.0)])],
        "flowChartDelay" => {
            let mut v = vec![Pos2::new(0.0, 0.0)];
            v.extend(ellipse_pts(w / 2.0, h / 2.0, w / 2.0, h / 2.0, -90.0, 90.0, 32).into_iter().map(|p| Pos2::new(p.x.max(w / 2.0), p.y)));
            v.push(Pos2::new(0.0, h));
            vec![Sub { pts: v, closed: true, fill: true, stroke: true, shade: 1.0 }]
        }
        "heart" => {
            let mut v = Vec::new();
            for i in 0..64 {
                let t = i as f32 / 64.0 * 2.0 * PI;
                let x = 16.0 * t.sin().powi(3);
                let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                v.push(Pos2::new(w / 2.0 + x / 34.0 * w, h * 0.42 - y / 30.0 * h));
            }
            vec![Sub { pts: v, closed: true, fill: true, stroke: true, shade: 1.0 }]
        }
        "line" | "straightConnector1" => vec![open(vec![Pos2::new(0.0, 0.0), Pos2::new(w, h)])],
        "bentConnector2" => vec![open(vec![Pos2::new(0.0, 0.0), Pos2::new(w, 0.0), Pos2::new(w, h)])],
        "bentConnector3" => {
            let x1 = w * adj("adj1", 50000.0);
            vec![open(vec![Pos2::new(0.0, 0.0), Pos2::new(x1, 0.0), Pos2::new(x1, h), Pos2::new(w, h)])]
        }
        "bentConnector4" | "bentConnector5" => {
            let x1 = w * adj("adj1", 50000.0);
            let y2 = h * adj("adj2", 50000.0);
            vec![open(vec![Pos2::new(0.0, 0.0), Pos2::new(x1, 0.0), Pos2::new(x1, y2), Pos2::new(w, y2), Pos2::new(w, h)])]
        }
        "curvedConnector2" | "curvedConnector3" | "curvedConnector4" | "curvedConnector5" => {
            let x1 = w * adj("adj1", 50000.0);
            let mut v = Vec::new();
            for i in 0..=32 {
                let t = i as f32 / 32.0;
                let mt = 1.0 - t;
                // cubic: (0,0) (x1,0) (x1,h) (w,h)
                let x = 3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x1 + t * t * t * w;
                let y = 3.0 * mt * t * t * h + t * t * t * h;
                v.push(Pos2::new(x, y));
            }
            vec![open(v)]
        }
        "arc" => {
            let a0 = adj("adj1", 16200000.0 / 1.0) * 100000.0 / 60000.0;
            let a1 = adj("adj2", 0.0) * 100000.0 / 60000.0;
            let a1 = if a1 <= a0 { a1 + 360.0 } else { a1 };
            vec![open(ellipse_pts(w / 2.0, h / 2.0, w / 2.0, h / 2.0, a0, a1, 48))]
        }
        "leftBracket" | "rightBracket" | "bracketPair" | "leftBrace" | "rightBrace" | "bracePair" => {
            let r = ss * 0.1;
            let left = |x0: f32, dir: f32| {
                vec![Pos2::new(x0 + dir * r, 0.0), Pos2::new(x0, r), Pos2::new(x0, h - r), Pos2::new(x0 + dir * r, h)]
            };
            match name {
                "leftBracket" | "leftBrace" => vec![open(left(0.0, 1.0).into_iter().map(|p| Pos2::new(p.x * w / (r.max(1.0)) .min(w), p.y)).collect())],
                "rightBracket" | "rightBrace" => vec![open(left(w, -1.0))],
                _ => vec![open(left(0.0, 1.0)), open(left(w, -1.0))],
            }
        }
        "smileyFace" => {
            let mut v = vec![ell()];
            v.push(Sub { pts: ellipse_pts(w * 0.35, h * 0.38, w * 0.05, h * 0.05, 0.0, 360.0, 16), closed: true, fill: true, stroke: true, shade: 0.5 });
            v.push(Sub { pts: ellipse_pts(w * 0.65, h * 0.38, w * 0.05, h * 0.05, 0.0, 360.0, 16), closed: true, fill: true, stroke: true, shade: 0.5 });
            v.push(open(ellipse_pts(w / 2.0, h * 0.5, w * 0.25, h * 0.2, 20.0, 160.0, 20)));
            v
        }
        _ => vec![rect()],
    }
}

fn custom(paths: &[CPath], w: f32, h: f32) -> Vec<Sub> {
    let mut out = Vec::new();
    for p in paths {
        let sx = if p.w > 0.0 { w / p.w } else { 1.0 / 12700.0 * 96.0 / 72.0 };
        let sy = if p.h > 0.0 { h / p.h } else { 1.0 / 12700.0 * 96.0 / 72.0 };
        let tp = |x: f32, y: f32| Pos2::new(x * sx, y * sy);
        let mut cur: Vec<Pos2> = Vec::new();
        let mut last = Pos2::ZERO;
        let mut flush = |cur: &mut Vec<Pos2>, closed: bool, out: &mut Vec<Sub>| {
            if cur.len() >= 2 {
                out.push(Sub { pts: std::mem::take(cur), closed, fill: p.fill && closed, stroke: p.stroke, shade: 1.0 });
            } else {
                cur.clear();
            }
        };
        for c in &p.cmds {
            match c {
                Cmd::Move(x, y) => {
                    flush(&mut cur, false, &mut out);
                    last = tp(*x, *y);
                    cur.push(last);
                }
                Cmd::Line(x, y) => {
                    last = tp(*x, *y);
                    cur.push(last);
                }
                Cmd::Cubic(pts) => {
                    let (p0, p1, p2, p3) = (last, tp(pts[0].0, pts[0].1), tp(pts[1].0, pts[1].1), tp(pts[2].0, pts[2].1));
                    for i in 1..=16 {
                        let t = i as f32 / 16.0;
                        let mt = 1.0 - t;
                        let q = p0.to_vec2() * mt * mt * mt + p1.to_vec2() * 3.0 * mt * mt * t + p2.to_vec2() * 3.0 * mt * t * t + p3.to_vec2() * t * t * t;
                        cur.push(q.to_pos2());
                    }
                    last = p3;
                }
                Cmd::Quad(pts) => {
                    let (p0, p1, p2) = (last, tp(pts[0].0, pts[0].1), tp(pts[1].0, pts[1].1));
                    for i in 1..=12 {
                        let t = i as f32 / 12.0;
                        let mt = 1.0 - t;
                        let q = p0.to_vec2() * mt * mt + p1.to_vec2() * 2.0 * mt * t + p2.to_vec2() * t * t;
                        cur.push(q.to_pos2());
                    }
                    last = p2;
                }
                Cmd::Arc { wr, hr, st, sw } => {
                    let (rx, ry) = (wr * sx, hr * sy);
                    let a0 = st.to_radians();
                    let c = last - Vec2::new(rx * a0.cos(), ry * a0.sin());
                    let n = ((sw.abs() / 10.0).ceil() as usize).max(2);
                    for i in 1..=n {
                        let a = (st + sw * i as f32 / n as f32).to_radians();
                        cur.push(c + Vec2::new(rx * a.cos(), ry * a.sin()));
                    }
                    last = *cur.last().unwrap();
                }
                Cmd::Close => {
                    let start = cur.first().copied();
                    flush(&mut cur, true, &mut out);
                    if let Some(s) = start {
                        last = s;
                    }
                }
            }
        }
        flush(&mut cur, false, &mut out);
    }
    out
}

// ============================================================== rendering

fn is_convex(pts: &[Pos2]) -> bool {
    let n = pts.len();
    if n < 4 {
        return true;
    }
    let mut sign = 0.0f32;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let c = pts[(i + 2) % n];
        let cr = (b - a).x * (c - b).y - (b - a).y * (c - b).x;
        if cr.abs() < 1e-4 {
            continue;
        }
        if sign == 0.0 {
            sign = cr.signum();
        } else if cr.signum() != sign {
            return false;
        }
    }
    true
}

/// Ear-clipping triangulation for simple polygons.
fn triangulate(pts: &[Pos2]) -> Vec<[u32; 3]> {
    let n = pts.len();
    if n < 3 {
        return vec![];
    }
    let area: f32 = (0..n).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        a.x * b.y - b.x * a.y
    }).sum();
    let orient = area.signum();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut tris = Vec::new();
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b - a).x * (c - a).y - (b - a).y * (c - a).x;
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut found = false;
        for k in 0..m {
            let (i0, i1, i2) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (pts[i0], pts[i1], pts[i2]);
            if cross(a, b, c) * orient <= 0.0 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                if j == i0 || j == i1 || j == i2 {
                    return false;
                }
                let p = pts[j];
                let d1 = cross(a, b, p) * orient;
                let d2 = cross(b, c, p) * orient;
                let d3 = cross(c, a, p) * orient;
                d1 > 0.0 && d2 > 0.0 && d3 > 0.0
            });
            if inside {
                continue;
            }
            tris.push([i0 as u32, i1 as u32, i2 as u32]);
            idx.remove(k);
            found = true;
            break;
        }
        if !found {
            break;
        }
    }
    // remaining (or degenerate) part: fan
    for k in 1..idx.len().saturating_sub(1) {
        tris.push([idx[0] as u32, idx[k] as u32, idx[k + 1] as u32]);
    }
    tris
}

fn fill_poly(p: &Painter, pts: &[Pos2], color: Color32) {
    if pts.len() < 3 {
        return;
    }
    if is_convex(pts) {
        p.add(Shape::convex_polygon(pts.to_vec(), color, Stroke::NONE));
        return;
    }
    let mut m = Mesh::default();
    for q in pts {
        m.colored_vertex(*q, color);
    }
    for t in triangulate(pts) {
        m.add_triangle(t[0], t[1], t[2]);
    }
    p.add(Shape::mesh(m));
    // soften the edge
    p.add(Shape::closed_line(pts.to_vec(), Stroke::new(0.6, color)));
}

fn shade(c: Color32, f: f32) -> Color32 {
    if f == 1.0 {
        return c;
    }
    let m = |x: u8| ((x as f32) * f).clamp(0.0, 255.0) as u8;
    if f > 1.0 {
        let l = |x: u8| (x as f32 + (255.0 - x as f32) * (f - 1.0)).clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(l(c.r()), l(c.g()), l(c.b()), c.a())
    } else {
        Color32::from_rgba_unmultiplied(m(c.r()), m(c.g()), m(c.b()), c.a())
    }
}

fn arrow_head(p: &Painter, tip: Pos2, from: Pos2, kind: &(String, String, String), lw: f32, color: Color32) {
    let dir = (tip - from).normalized();
    if !dir.x.is_finite() {
        return;
    }
    let size = |s: &str| match s {
        "sm" => 2.0,
        "lg" => 5.0,
        _ => 3.0,
    };
    let base = lw.max(1.0);
    let len = base * size(&kind.2) + 2.0;
    let wid = base * size(&kind.1) + 2.0;
    let nrm = Vec2::new(-dir.y, dir.x);
    let back = tip - dir * len;
    match kind.0.as_str() {
        "arrow" => {
            let s = Stroke::new(lw, color);
            p.line_segment([tip, back + nrm * wid / 2.0], s);
            p.line_segment([tip, back - nrm * wid / 2.0], s);
        }
        "oval" => {
            p.circle_filled(tip, wid / 2.0, color);
        }
        "diamond" => {
            let c = tip;
            let pts = vec![c + dir * len / 2.0, c + nrm * wid / 2.0, c - dir * len / 2.0, c - nrm * wid / 2.0];
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        "stealth" => {
            let pts = vec![tip, back + nrm * wid / 2.0, tip - dir * len * 0.6, back - nrm * wid / 2.0];
            fill_poly(p, &pts, color);
        }
        _ => {
            p.add(Shape::convex_polygon(vec![tip, back + nrm * wid / 2.0, back - nrm * wid / 2.0], color, Stroke::NONE));
        }
    }
}

pub struct Env<'a> {
    pub z: f32,
    pub family: &'a dyn Fn(&str, bool) -> (FontFamily, bool),
    pub fonts: &'a ThemeFonts,
}

pub fn draw_leaf(p: &Painter, anchor: Rect, leaf: &Leaf, env: &Env) {
    let z = env.z;
    let [fx0, fy0, fx1, fy1] = leaf.frac;
    let r = Rect::from_min_max(
        Pos2::new(anchor.left() + fx0 * anchor.width(), anchor.top() + fy0 * anchor.height()),
        Pos2::new(anchor.left() + fx1 * anchor.width(), anchor.top() + fy1 * anchor.height()),
    );
    let (w, h) = (r.width().max(0.0), r.height().max(0.0));
    let mut subs = match &leaf.geom {
        Geom::Preset(n, av) => preset(n, av, w, h),
        Geom::Custom(paths) => custom(paths, w, h),
    };
    // closed outlines must not repeat their first point (causes a spike at the joint)
    for s in subs.iter_mut().filter(|s| s.closed) {
        while s.pts.len() > 3 && (s.pts[0] - *s.pts.last().unwrap()).length() < 0.01 {
            s.pts.pop();
        }
    }
    let c = r.center();
    let rot = egui::emath::Rot2::from_angle(leaf.rot.to_radians());
    let xf = |q: Pos2| -> Pos2 {
        let mut x = q.x;
        let mut y = q.y;
        if leaf.flip_h {
            x = w - x;
        }
        if leaf.flip_v {
            y = h - y;
        }
        let local = Pos2::new(r.left() + x, r.top() + y);
        if leaf.rot != 0.0 { c + rot * (local - c) } else { local }
    };
    // fill
    if let Some(fc) = leaf.fill {
        for s in subs.iter().filter(|s| s.fill && s.closed) {
            let pts: Vec<Pos2> = s.pts.iter().map(|q| xf(*q)).collect();
            let col = if s.shade < 0.0 { Color32::WHITE } else { shade(fc, s.shade) };
            fill_poly(p, &pts, col);
        }
    }
    // outline
    if let Some(ls) = &leaf.line {
        let lw = (ls.width_pt * 4.0 / 3.0 * z).max(0.75);
        let stroke = Stroke::new(lw, ls.color);
        for s in subs.iter().filter(|s| s.stroke) {
            let mut pts: Vec<Pos2> = s.pts.iter().map(|q| xf(*q)).collect();
            if pts.len() < 2 {
                continue;
            }
            if s.closed {
                pts.push(pts[0]);
            }
            if ls.dash != "solid" {
                let (d, g) = match ls.dash.as_str() {
                    "dot" | "sysDot" => (lw, lw * 1.5),
                    "lgDash" | "lgDashDot" | "lgDashDotDot" => (lw * 8.0, lw * 3.0),
                    _ => (lw * 4.0, lw * 3.0),
                };
                for sh in Shape::dashed_line(&pts, stroke, d, g) {
                    p.add(sh);
                }
            } else if s.closed {
                pts.pop();
                p.add(Shape::closed_line(pts, stroke));
            } else {
                p.add(Shape::line(pts.clone(), stroke));
            }
        }
        // arrow heads on open paths
        if let Some(s) = subs.iter().find(|s| !s.closed && s.stroke) {
            let pts: Vec<Pos2> = s.pts.iter().map(|q| xf(*q)).collect();
            if pts.len() >= 2 {
                if let Some(hd) = &ls.head {
                    arrow_head(p, pts[0], pts[1], hd, lw, ls.color);
                }
                if let Some(tl) = &ls.tail {
                    let n = pts.len();
                    arrow_head(p, pts[n - 1], pts[n - 2], tl, lw, ls.color);
                }
            }
        }
    }
    // text
    if leaf.paras.iter().any(|pa| pa.runs.iter().any(|r| !r.text.trim().is_empty())) {
        draw_text(p, r, leaf, env, c, rot);
    }
}

fn resolve_font<'a>(name: Option<&'a str>, f: &'a ThemeFonts) -> &'a str {
    match name {
        Some("+mn-lt") | None => &f.minor,
        Some("+mj-lt") => &f.major,
        Some("+mn-ea") => if f.minor_ea.is_empty() { &f.minor } else { &f.minor_ea },
        Some("+mj-ea") => if f.major_ea.is_empty() { &f.major } else { &f.major_ea },
        Some(n) => n,
    }
}

fn draw_text(p: &Painter, r: Rect, leaf: &Leaf, env: &Env, c: Pos2, rot: egui::emath::Rot2) {
    let z = env.z;
    let emu = 9525.0;
    let b = &leaf.body;
    // vertical text: lay out in a box rotated by 90°
    let (bw, bh) = if b.vert { (r.height(), r.width()) } else { (r.width(), r.height()) };
    let l = b.ins[0] / emu * z;
    let t = b.ins[1] / emu * z;
    let rr = b.ins[2] / emu * z;
    let bb = b.ins[3] / emu * z;
    let avail = (bw - l - rr).max(4.0);
    let default_color = b.default_color.unwrap_or(Color32::BLACK);
    let mut galleys = Vec::new();
    for pa in &leaf.paras {
        let mut job = LayoutJob::default();
        let mut fake_bold = false;
        for run in &pa.runs {
            let size = run.size.unwrap_or(11.0) * 96.0 / 72.0 * z;
            let fname = resolve_font(run.font.as_deref(), env.fonts);
            let (fam, fb) = (env.family)(fname, run.bold.unwrap_or(false));
            fake_bold |= fb;
            job.append(
                &run.text,
                0.0,
                TextFormat {
                    font_id: FontId::new(size.max(1.0), fam),
                    color: run.color.unwrap_or(default_color),
                    italics: run.italic,
                    ..Default::default()
                },
            );
        }
        if job.text.is_empty() {
            let size = pa.end_size.unwrap_or(11.0) * 96.0 / 72.0 * z;
            let (fam, _) = (env.family)(&env.fonts.minor, false);
            job.append(" ", 0.0, TextFormat { font_id: FontId::new(size.max(1.0), fam), ..Default::default() });
        }
        job.halign = match pa.align.as_str() {
            "ctr" => Align::Center,
            "r" => Align::RIGHT,
            _ => Align::LEFT,
        };
        if b.wrap {
            job.wrap.max_width = avail;
        }
        let g = p.layout_job(job);
        galleys.push((g, fake_bold));
    }
    let total: f32 = galleys.iter().map(|(g, _)| g.size().y).sum();
    let mut y = match b.anchor.as_str() {
        "ctr" => (bh - total) / 2.0,
        "b" => bh - bb - total,
        _ => t,
    };
    // box origin before rotation (local coordinates centred on the shape)
    let local_origin = Pos2::new(c.x - bw / 2.0, c.y - bh / 2.0);
    let angle = leaf.rot.to_radians() + if b.vert { PI / 2.0 } else { 0.0 };
    let rot_all = egui::emath::Rot2::from_angle(angle);
    let _ = rot;
    let clip = p.clip_rect();
    for (g, fb) in galleys {
        let x = match g.job.halign {
            Align::Center => {
                if b.anchor_ctr { bw / 2.0 } else { l + avail / 2.0 }
            }
            Align::Max => bw - rr,
            _ => l,
        };
        let pos = local_origin + Vec2::new(x, y);
        let pos = if angle != 0.0 { c + rot_all * (pos - c) } else { pos };
        let shape = TextShape::new(pos, g.clone(), default_color).with_angle(angle);
        p.with_clip_rect(clip).add(shape.clone());
        if fb {
            let mut s2 = shape;
            s2.pos += rot_all * Vec2::new(0.6 * z.max(0.7), 0.0);
            p.add(s2);
        }
        y += g.size().y;
    }
}
