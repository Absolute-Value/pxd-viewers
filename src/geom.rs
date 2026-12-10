//! DrawingML geometry: preset shapes (from the ECMA presetShapeDefinitions) and custom geometry.
//! Guides are evaluated with the DrawingML formula language; paths are built in shape-local
//! coordinates (same unit as the w/h passed in).

use roxmltree::{Document, Node};
use std::collections::HashMap;
use std::sync::OnceLock;
use tiny_skia::{Path, PathBuilder};

static PRESETS_SRC: &str = include_str!("../assets/presetShapeDefinitions.xml");

fn presets() -> &'static Document<'static> {
    static DOC: OnceLock<Document<'static>> = OnceLock::new();
    DOC.get_or_init(|| Document::parse(PRESETS_SRC).expect("preset xml"))
}

fn preset_node(name: &str) -> Option<Node<'static, 'static>> {
    static IDX: OnceLock<HashMap<&'static str, roxmltree::NodeId>> = OnceLock::new();
    let doc = presets();
    let idx = IDX.get_or_init(|| {
        doc.root_element()
            .children()
            .filter(|n| n.is_element())
            .map(|n| (n.tag_name().name(), n.id()))
            .collect()
    });
    idx.get(name).and_then(|id| doc.get_node(*id))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FillMode {
    None,
    Norm,
    Lighten,
    LightenLess,
    Darken,
    DarkenLess,
}

pub struct GeomPath {
    pub path: Path,
    pub fill: FillMode,
    pub stroke: bool,
}

pub struct Geometry {
    pub paths: Vec<GeomPath>,
    /// text rectangle l,t,r,b in local coordinates
    pub text_rect: (f32, f32, f32, f32),
}

/// Build a preset geometry. `adj` are avLst overrides from the shape (name, formula).
pub fn preset(name: &str, w: f64, h: f64, adj: &[(String, String)]) -> Option<Geometry> {
    let n = preset_node(name)?;
    Some(eval(n, w, h, adj))
}

pub fn custom(n: Node, w: f64, h: f64) -> Geometry {
    eval(n, w, h, &[])
}

pub fn rect(w: f64, h: f64) -> Geometry {
    preset("rect", w, h, &[]).unwrap()
}

struct Vars {
    v: HashMap<String, f64>,
}

impl Vars {
    fn new(w: f64, h: f64) -> Self {
        let mut v = HashMap::new();
        let ss = w.min(h);
        let ls = w.max(h);
        let ins = |v: &mut HashMap<String, f64>, k: &str, x: f64| {
            v.insert(k.to_string(), x);
        };
        ins(&mut v, "w", w);
        ins(&mut v, "h", h);
        ins(&mut v, "l", 0.0);
        ins(&mut v, "t", 0.0);
        ins(&mut v, "r", w);
        ins(&mut v, "b", h);
        ins(&mut v, "hc", w / 2.0);
        ins(&mut v, "vc", h / 2.0);
        ins(&mut v, "ss", ss);
        ins(&mut v, "ls", ls);
        for d in [2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 32.0] {
            ins(&mut v, &format!("wd{}", d as i32), w / d);
            ins(&mut v, &format!("hd{}", d as i32), h / d);
            ins(&mut v, &format!("ssd{}", d as i32), ss / d);
        }
        ins(&mut v, "cd2", 10800000.0);
        ins(&mut v, "cd4", 5400000.0);
        ins(&mut v, "cd8", 2700000.0);
        ins(&mut v, "3cd4", 16200000.0);
        ins(&mut v, "3cd8", 8100000.0);
        ins(&mut v, "5cd8", 13500000.0);
        ins(&mut v, "7cd8", 18900000.0);
        Vars { v }
    }

    fn get(&self, s: &str) -> f64 {
        if let Some(x) = self.v.get(s) {
            return *x;
        }
        s.parse::<f64>().unwrap_or(0.0)
    }

    fn eval(&mut self, name: &str, fmla: &str) {
        let t: Vec<&str> = fmla.split_whitespace().collect();
        if t.is_empty() {
            return;
        }
        let a = |i: usize| t.get(i).map(|s| self.get(s)).unwrap_or(0.0);
        let ang = |x: f64| (x / 60000.0).to_radians();
        let r = match t[0] {
            "val" => a(1),
            "*/" => {
                let z = a(3);
                if z == 0.0 { 0.0 } else { a(1) * a(2) / z }
            }
            "+-" => a(1) + a(2) - a(3),
            "+/" => {
                let z = a(3);
                if z == 0.0 { 0.0 } else { (a(1) + a(2)) / z }
            }
            "?:" => {
                if a(1) > 0.0 { a(2) } else { a(3) }
            }
            "abs" => a(1).abs(),
            "at2" => a(2).atan2(a(1)).to_degrees() * 60000.0,
            "cat2" => a(1) * a(3).atan2(a(2)).cos(),
            "sat2" => a(1) * a(3).atan2(a(2)).sin(),
            "cos" => a(1) * ang(a(2)).cos(),
            "sin" => a(1) * ang(a(2)).sin(),
            "tan" => a(1) * ang(a(2)).tan(),
            "max" => a(1).max(a(2)),
            "min" => a(1).min(a(2)),
            "mod" => (a(1) * a(1) + a(2) * a(2) + a(3) * a(3)).sqrt(),
            "pin" => {
                let (lo, x, hi) = (a(1), a(2), a(3));
                if x < lo { lo } else if x > hi { hi } else { x }
            }
            "sqrt" => a(1).max(0.0).sqrt(),
            _ => 0.0,
        };
        self.v.insert(name.to_string(), r);
    }
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

fn eval(def: Node, w: f64, h: f64, adj: &[(String, String)]) -> Geometry {
    let mut vars = Vars::new(w, h);
    if let Some(av) = child(def, "avLst") {
        for gd in av.children().filter(|c| c.is_element()) {
            let name = gd.attribute("name").unwrap_or("");
            let f = adj
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, f)| f.as_str())
                .unwrap_or(gd.attribute("fmla").unwrap_or(""));
            vars.eval(name, f);
        }
    }
    // adjust values given by the shape but not declared (custom geometries)
    for (n, f) in adj {
        if !vars.v.contains_key(n) {
            vars.eval(n, f);
        }
    }
    if let Some(gl) = child(def, "gdLst") {
        for gd in gl.children().filter(|c| c.is_element()) {
            vars.eval(gd.attribute("name").unwrap_or(""), gd.attribute("fmla").unwrap_or(""));
        }
    }

    let text_rect = child(def, "rect")
        .map(|r| {
            let g = |a: &str, d: f64| r.attribute(a).map(|s| vars.get(s)).unwrap_or(d);
            (g("l", 0.0) as f32, g("t", 0.0) as f32, g("r", w) as f32, g("b", h) as f32)
        })
        .unwrap_or((0.0, 0.0, w as f32, h as f32));

    let mut paths = Vec::new();
    if let Some(pl) = child(def, "pathLst") {
        for p in pl.children().filter(|c| c.is_element() && c.tag_name().name() == "path") {
            if let Some(gp) = build_path(p, &vars, w, h) {
                paths.push(gp);
            }
        }
    }
    Geometry { paths, text_rect }
}

fn build_path(p: Node, vars: &Vars, w: f64, h: f64) -> Option<GeomPath> {
    let pw = p.attribute("w").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let ph = p.attribute("h").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let sx = if pw > 0.0 { w / pw } else { 1.0 };
    let sy = if ph > 0.0 { h / ph } else { 1.0 };
    let fill = match p.attribute("fill") {
        Some("none") => FillMode::None,
        Some("lighten") => FillMode::Lighten,
        Some("lightenLess") => FillMode::LightenLess,
        Some("darken") => FillMode::Darken,
        Some("darkenLess") => FillMode::DarkenLess,
        _ => FillMode::Norm,
    };
    let stroke = !matches!(p.attribute("stroke"), Some("0") | Some("false"));

    let pt = |n: Node| -> (f64, f64) {
        let x = n.attribute("x").map(|s| vars.get(s)).unwrap_or(0.0) * sx;
        let y = n.attribute("y").map(|s| vars.get(s)).unwrap_or(0.0) * sy;
        (x, y)
    };

    let mut pb = PathBuilder::new();
    let mut cur = (0.0f64, 0.0f64);
    let mut start = (0.0f64, 0.0f64);
    let mut has_move = false;
    for c in p.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "moveTo" => {
                if let Some(q) = child(c, "pt") {
                    cur = pt(q);
                    start = cur;
                    pb.move_to(cur.0 as f32, cur.1 as f32);
                    has_move = true;
                }
            }
            "lnTo" => {
                if let Some(q) = child(c, "pt") {
                    cur = pt(q);
                    if !has_move {
                        pb.move_to(cur.0 as f32, cur.1 as f32);
                        has_move = true;
                    } else {
                        pb.line_to(cur.0 as f32, cur.1 as f32);
                    }
                }
            }
            "cubicBezTo" => {
                let ps: Vec<(f64, f64)> = c.children().filter(|c| c.is_element()).map(pt).collect();
                if ps.len() == 3 {
                    if !has_move {
                        pb.move_to(cur.0 as f32, cur.1 as f32);
                        has_move = true;
                    }
                    pb.cubic_to(
                        ps[0].0 as f32, ps[0].1 as f32, ps[1].0 as f32, ps[1].1 as f32, ps[2].0 as f32,
                        ps[2].1 as f32,
                    );
                    cur = ps[2];
                }
            }
            "quadBezTo" => {
                let ps: Vec<(f64, f64)> = c.children().filter(|c| c.is_element()).map(pt).collect();
                if ps.len() == 2 {
                    if !has_move {
                        pb.move_to(cur.0 as f32, cur.1 as f32);
                        has_move = true;
                    }
                    pb.quad_to(ps[0].0 as f32, ps[0].1 as f32, ps[1].0 as f32, ps[1].1 as f32);
                    cur = ps[1];
                }
            }
            "arcTo" => {
                let g = |a: &str| c.attribute(a).map(|s| vars.get(s)).unwrap_or(0.0);
                let wr = g("wR") * sx;
                let hr = g("hR") * sy;
                let st = g("stAng") / 60000.0;
                let sw = g("swAng") / 60000.0;
                if !has_move {
                    pb.move_to(cur.0 as f32, cur.1 as f32);
                    has_move = true;
                }
                cur = arc_to(&mut pb, cur, wr, hr, st, sw);
            }
            "close" => {
                pb.close();
                cur = start;
                has_move = false;
            }
            _ => {}
        }
    }
    let path = pb.finish()?;
    Some(GeomPath { path, fill, stroke })
}

/// Parametric angle on an ellipse for a visual angle (degrees).
fn param_angle(wr: f64, hr: f64, deg: f64) -> f64 {
    let a = deg.to_radians();
    (wr * a.sin()).atan2(hr * a.cos())
}

fn arc_to(pb: &mut PathBuilder, cur: (f64, f64), wr: f64, hr: f64, st: f64, sw: f64) -> (f64, f64) {
    if wr.abs() < 1e-9 || hr.abs() < 1e-9 || sw.abs() < 1e-9 {
        return cur;
    }
    let t0 = param_angle(wr, hr, st);
    let cx = cur.0 - wr * t0.cos();
    let cy = cur.1 - hr * t0.sin();
    // split into <= 90 degree segments
    let n = ((sw.abs() / 90.0).ceil() as usize).max(1);
    let mut prev_t = t0;
    let mut prev_a = st;
    let mut end = cur;
    for i in 1..=n {
        let a = st + sw * i as f64 / n as f64;
        let mut t = param_angle(wr, hr, a);
        // unwrap so the parametric sweep follows the visual sweep direction
        let expected = prev_t + (a - prev_a).to_radians();
        while t - expected > std::f64::consts::PI {
            t -= 2.0 * std::f64::consts::PI;
        }
        while expected - t > std::f64::consts::PI {
            t += 2.0 * std::f64::consts::PI;
        }
        // cubic approximation of elliptic arc prev_t -> t
        let d = t - prev_t;
        let k = 4.0 / 3.0 * (d / 4.0).tan();
        let (s0, c0) = prev_t.sin_cos();
        let (s1, c1) = t.sin_cos();
        let p0 = (cx + wr * c0, cy + hr * s0);
        let p3 = (cx + wr * c1, cy + hr * s1);
        let p1 = (p0.0 - k * wr * s0, p0.1 + k * hr * c0);
        let p2 = (p3.0 + k * wr * s1, p3.1 - k * hr * c1);
        pb.cubic_to(p1.0 as f32, p1.1 as f32, p2.0 as f32, p2.1 as f32, p3.0 as f32, p3.1 as f32);
        end = p3;
        prev_t = t;
        prev_a = a;
    }
    end
}
