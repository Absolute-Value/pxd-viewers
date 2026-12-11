//! Text body layout and rendering (a:txBody) with PowerPoint-style property inheritance.

use crate::color::{self, ColorCtx, Rgba};
use cosmic_text::{
    Attrs, Buffer, CacheKey, CacheKeyFlags, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight,
    Wrap,
};
use roxmltree::Node;
use std::collections::HashMap;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

pub const EMU_PER_PT: f32 = 12700.0;

#[derive(Clone, Default, Debug)]
pub struct ThemeFonts {
    pub major_latin: String,
    pub minor_latin: String,
    pub major_ea: String,
    pub minor_ea: String,
}

pub struct TextEngine {
    pub fs: FontSystem,
    pub swash: SwashCache,
    family_cache: HashMap<String, String>,
    metrics_cache: HashMap<cosmic_text::fontdb::ID, (f32, f32)>,
}

/// Inheritance chains needed to lay out a text body.
pub struct TextCtx<'a, 'c> {
    /// a:lstStyle-like nodes (children lvl1pPr..lvl9pPr), highest priority first
    pub lst: Vec<Node<'a, 'a>>,
    /// a:bodyPr nodes, highest priority first
    pub body: Vec<Node<'a, 'a>>,
    /// colour from p:style/a:fontRef
    pub font_ref_color: Option<Rgba>,
    /// font from p:style/a:fontRef (true = major)
    pub font_ref_major: Option<bool>,
    pub cc: &'c ColorCtx,
    pub fonts: &'c ThemeFonts,
    pub slide_num: usize,
    /// table cell text style overrides (bold, colour)
    pub force_bold: Option<bool>,
    pub force_color: Option<Rgba>,
    /// table cells: margins (l,t,r,b EMU) and anchor replace bodyPr values
    pub insets: Option<[f32; 4]>,
    pub anchor: Option<String>,
    /// lst[0] is the shape's own lstStyle
    pub own_lst: bool,
}

#[derive(Clone, Debug)]
struct RunStyle {
    size: f32, // pt
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    color: Rgba,
    latin: String,
    ea: String,
    baseline: f32, // fraction of size
    caps: bool,
    spc: f32, // pt
    highlight: Option<Rgba>,
}

struct Segment {
    text: String,
    style: RunStyle,
}

enum Bullet {
    None,
    Char { ch: String, font: Option<String>, color: Option<Rgba>, size_pct: f32, size_pts: Option<f32> },
    Num { scheme: String, start: i32, font: Option<String>, color: Option<Rgba>, size_pct: f32, size_pts: Option<f32> },
}

struct ParaLayout {
    buffer: Buffer,
    styles: Vec<RunStyle>,
    x_offset: f32,  // marL in pt
    width: f32,     // available width
    align: String,
    lines: Vec<LineInfo>,
    space_before: f32,
    space_after: f32,
    height: f32,
    bullet: Option<(String, RunStyle, f32)>, // text, style, x position (pt, relative to inset)
    empty: bool,
}

struct LineInfo {
    top: f32,
    baseline: f32,
    width: f32,
}

fn attr_f(n: Node, a: &str) -> Option<f32> {
    n.attribute(a).and_then(|v| v.parse::<f32>().ok())
}

fn el<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

/// First chain node carrying attribute `a`.
fn chain_attr<'a>(chain: &[Node<'a, 'a>], a: &str) -> Option<&'a str> {
    chain.iter().find_map(|n| n.attribute(a))
}

fn chain_child<'a>(chain: &[Node<'a, 'a>], name: &str) -> Option<Node<'a, 'a>> {
    chain.iter().find_map(|n| el(*n, name))
}

fn is_ea(c: char) -> bool {
    let u = c as u32;
    matches!(u,
        0x1100..=0x11FF | 0x2E80..=0x2FDF | 0x2FF0..=0x303F | 0x3040..=0x30FF | 0x3100..=0x31FF |
        0x3200..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F |
        0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

impl TextEngine {
    pub fn new() -> Self {
        let fs = FontSystem::new_with_locale_and_db("ja-JP".to_string(), {
            let mut db = cosmic_text::fontdb::Database::new();
            db.load_system_fonts();
            db
        });
        TextEngine { fs, swash: SwashCache::new(), family_cache: HashMap::new(), metrics_cache: HashMap::new() }
    }

    fn has_family(&self, name: &str) -> bool {
        self.fs.db().faces().any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
    }

    /// Map a requested family to one that is installed (with metric-compatible substitutes).
    pub fn resolve_family(&mut self, name: &str) -> String {
        if let Some(r) = self.family_cache.get(name) {
            return r.clone();
        }
        let mut cands: Vec<&str> = vec![name];
        let subs: &[&str] = match name {
            "Calibri" | "Calibri Light" => &["Carlito"],
            "Cambria" => &["Caladea"],
            "Arial" | "Helvetica" => &["Liberation Sans", "Arimo", "DejaVu Sans"],
            "Times New Roman" => &["Liberation Serif", "Tinos", "DejaVu Serif"],
            "Courier New" => &["Liberation Mono", "Cousine", "DejaVu Sans Mono"],
            "Segoe UI" | "Segoe UI Light" | "Segoe UI Semibold" | "Aptos" | "Aptos Display" | "Verdana"
            | "Tahoma" => &["Carlito", "Liberation Sans", "DejaVu Sans"],
            "Georgia" => &["Liberation Serif", "DejaVu Serif"],
            "Consolas" => &["Liberation Mono", "DejaVu Sans Mono"],
            "游ゴシック" | "游ゴシック Light" | "Yu Gothic" | "Yu Gothic Light" | "Yu Gothic UI" | "メイリオ"
            | "Meiryo" | "Meiryo UI" | "ＭＳ Ｐゴシック" | "MS PGothic" | "ＭＳ ゴシック" | "MS Gothic"
            | "游ゴシック Medium" | "BIZ UDPゴシック" | "BIZ UDゴシック" | "ヒラギノ角ゴ ProN W3" | "BIZ UDPGothic" => {
                &["Yu Gothic", "Meiryo", "MS PGothic", "IPAPGothic", "IPAGothic", "Noto Sans CJK JP"]
            }
            "游明朝" | "Yu Mincho" | "ＭＳ Ｐ明朝" | "MS PMincho" | "ＭＳ 明朝" | "MS Mincho" => {
                &["Yu Mincho", "MS PMincho", "IPAPMincho", "IPAMincho", "Noto Serif CJK JP", "IPAPGothic"]
            }
            _ => &[],
        };
        cands.extend_from_slice(subs);
        let found = cands.iter().find(|c| self.has_family(c)).map(|s| s.to_string());
        let r = found.unwrap_or_else(|| {
            for d in ["Calibri", "Carlito", "Arial", "Liberation Sans", "DejaVu Sans"] {
                if self.has_family(d) {
                    return d.to_string();
                }
            }
            "sans-serif".to_string()
        });
        self.family_cache.insert(name.to_string(), r.clone());
        r
    }

    /// (ascent, descent) in em units for a font face.
    fn face_metrics(&mut self, id: cosmic_text::fontdb::ID, weight: Weight) -> (f32, f32) {
        if let Some(m) = self.metrics_cache.get(&id) {
            return *m;
        }
        let m = self
            .fs
            .get_font(id, weight)
            .map(|f| {
                let sw = f.as_swash();
                let m = sw.metrics(&[]);
                let upm = m.units_per_em.max(1) as f32;
                // Prefer the OS/2 Windows metrics as PowerPoint does.
                let (a, d) = os2_win_metrics(f.data()).unwrap_or((m.ascent, m.descent.abs()));
                (a / upm, d / upm)
            })
            .unwrap_or((0.9, 0.25));
        self.metrics_cache.insert(id, m);
        m
    }

    /// Lay out and draw a text body inside `rect` (l,t,r,b in local EMU), drawn with `xf`
    /// (local EMU -> device).
    pub fn draw(
        &mut self,
        tctx: &TextCtx,
        tx_body: Node,
        rect: (f32, f32, f32, f32),
        xf: Transform,
        pm: Option<&mut Pixmap>,
    ) -> f32 {
        // ---- body properties
        let mut body_chain: Vec<Node> = Vec::new();
        if let Some(bp) = el(tx_body, "bodyPr") {
            body_chain.push(bp);
        }
        body_chain.extend(tctx.body.iter().copied());
        let ins = |a: &str, d: f32| chain_attr(&body_chain, a).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
        let [l_ins, t_ins, r_ins, b_ins] = match tctx.insets {
            Some(i) => i.map(|v| v / EMU_PER_PT),
            None => [
                ins("lIns", 91440.0) / EMU_PER_PT,
                ins("tIns", 45720.0) / EMU_PER_PT,
                ins("rIns", 91440.0) / EMU_PER_PT,
                ins("bIns", 45720.0) / EMU_PER_PT,
            ],
        };
        let anchor = tctx.anchor.as_deref().or(chain_attr(&body_chain, "anchor")).unwrap_or("t");
        let anchor_ctr = matches!(chain_attr(&body_chain, "anchorCtr"), Some("1") | Some("true"));
        let wrap = chain_attr(&body_chain, "wrap").unwrap_or("square") != "none";
        let vert = chain_attr(&body_chain, "vert").unwrap_or("horz");
        let body_rot = chain_attr(&body_chain, "rot").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 60000.0;
        let (mut font_scale, mut ln_red) = (1.0f32, 0.0f32);
        for b in &body_chain {
            if let Some(a) = el(*b, "normAutofit") {
                font_scale = attr_f(a, "fontScale").map(|v| v / 100000.0).unwrap_or(1.0);
                ln_red = attr_f(a, "lnSpcReduction").map(|v| v / 100000.0).unwrap_or(0.0);
                break;
            }
            if el(*b, "spAutoFit").is_some() || el(*b, "noAutofit").is_some() {
                break;
            }
        }

        // box in pt
        let (bx0, by0, bx1, by1) = (rect.0 / EMU_PER_PT, rect.1 / EMU_PER_PT, rect.2 / EMU_PER_PT, rect.3 / EMU_PER_PT);
        let vertical = matches!(vert, "vert" | "vert270" | "eaVert" | "wordArtVert" | "mongolianVert" | "wordArtVertRtl");
        let (box_w, box_h) = if vertical { (by1 - by0, bx1 - bx0) } else { (bx1 - bx0, by1 - by0) };
        let inner_w = (box_w - l_ins - r_ins).max(1.0);
        let inner_h = box_h - t_ins - b_ins;

        // ---- paragraphs
        let mut paras: Vec<ParaLayout> = Vec::new();
        let mut autonum: HashMap<usize, i32> = HashMap::new();
        for p in tx_body.children().filter(|c| c.is_element() && c.tag_name().name() == "p") {
            if let Some(pl) = self.layout_para(tctx, p, inner_w, wrap, font_scale, ln_red, &mut autonum) {
                paras.push(pl);
            }
        }

        // ---- vertical placement
        let mut y = 0.0f32;
        let mut positions = Vec::with_capacity(paras.len());
        for (i, p) in paras.iter().enumerate() {
            if i > 0 {
                y += p.space_before;
            }
            positions.push(y);
            y += p.height;
            if i + 1 < paras.len() {
                y += p.space_after;
            }
        }
        let total_h = y;
        let Some(pm) = pm else {
            return (total_h + t_ins + b_ins) * EMU_PER_PT;
        };
        let y0 = match anchor {
            "ctr" => t_ins + (inner_h - total_h) / 2.0,
            "b" => t_ins + inner_h - total_h,
            _ => t_ins,
        };
        let mut x_shift = 0.0;
        if anchor_ctr {
            let maxw = paras.iter().flat_map(|p| p.lines.iter().map(|l| l.width + p.x_offset)).fold(0.0f32, f32::max);
            x_shift = (inner_w - maxw) / 2.0;
        }

        // text-space -> local EMU transform
        let mut txf = Transform::from_translate(bx0, by0);
        match vert {
            "vert" | "eaVert" => {
                txf = Transform::from_translate(bx1, by0).pre_concat(Transform::from_rotate(90.0));
            }
            "vert270" => {
                txf = Transform::from_translate(bx0, by1).pre_concat(Transform::from_rotate(-90.0));
            }
            _ => {}
        }
        if body_rot != 0.0 {
            let (cx, cy) = ((bx0 + bx1) / 2.0, (by0 + by1) / 2.0);
            txf = Transform::from_rotate_at(body_rot, cx, cy).pre_concat(txf);
        }
        let full = xf.pre_scale(EMU_PER_PT, EMU_PER_PT).pre_concat(txf);

        for (p, py) in paras.iter().zip(positions) {
            self.draw_para(p, l_ins + x_shift, y0 + py, full, pm);
        }
        (total_h + t_ins + b_ins) * EMU_PER_PT
    }

    /// UI text (toolbar, start screen; docs/design.md): BIZ UDPGothic for Latin and Japanese.
    /// Same coordinates as `simple_text`. Only measures when `pm` is None. Returns width in pt.
    #[allow(clippy::too_many_arguments)]
    pub fn ui_text(&mut self, t: &str, size: f32, bold: bool, color: Rgba, x: f32, y: f32, ha: f32, xf: Transform, pm: Option<&mut Pixmap>) -> f32 {
        let fam = self.resolve_family("BIZ UDPGothic");
        let st = RunStyle {
            size,
            bold,
            italic: false,
            underline: false,
            strike: false,
            color,
            latin: fam.clone(),
            ea: fam,
            baseline: 0.0,
            caps: false,
            spc: 0.0,
            highlight: None,
        };
        let w = self.measure_string(t, &st);
        if let Some(pm) = pm {
            self.draw_string(t, &st, x - w * ha, y + size * 0.35, xf.pre_scale(EMU_PER_PT, EMU_PER_PT), pm);
        }
        w
    }

    /// Draw a single line of text. (x, y) in pt within `xf` scaled by EMU_PER_PT; `ha` 0=left,
    /// 0.5=center, 1=right; y is the vertical centre of the text. Returns width in pt.
    #[allow(clippy::too_many_arguments)]
    pub fn simple_text(
        &mut self,
        t: &str,
        size: f32,
        bold: bool,
        color: Rgba,
        family: &str,
        x: f32,
        y: f32,
        ha: f32,
        rot: f32,
        xf: Transform,
        pm: Option<&mut Pixmap>,
    ) -> f32 {
        let fam = self.resolve_family(family);
        let ea = self.resolve_family("游ゴシック");
        let st = RunStyle {
            size,
            bold,
            italic: false,
            underline: false,
            strike: false,
            color,
            latin: fam,
            ea,
            baseline: 0.0,
            caps: false,
            spc: 0.0,
            highlight: None,
        };
        let w = self.measure_string(t, &st);
        if let Some(pm) = pm {
            let full = xf.pre_scale(EMU_PER_PT, EMU_PER_PT).pre_concat(Transform::from_rotate_at(rot, x, y));
            self.draw_string(t, &st, x - w * ha, y + size * 0.35, full, pm);
        }
        w
    }

    fn measure_string(&mut self, t: &str, st: &RunStyle) -> f32 {
        let mut buffer = Buffer::new(&mut self.fs, Metrics::new(st.size, st.size * 1.2));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        let a = Attrs::new()
            .family(Family::Name(&st.latin))
            .weight(if st.bold { Weight::BOLD } else { Weight::NORMAL })
            .metrics(Metrics::new(st.size, st.size * 1.2));
        buffer.set_text(t, &a, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fs, false);
        buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
    }

    fn run_style(&mut self, tctx: &TextCtx, chain: &[Node], boundary: usize, font_scale: f32, in_hlink: bool) -> RunStyle {
        let a = |n: &str| chain_attr(chain, n);
        let size = a("sz").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0).unwrap_or(18.0) * font_scale;
        let own_b = chain[..boundary.min(chain.len())].iter().find_map(|n| n.attribute("b"));
        let bold = match (own_b, tctx.force_bold) {
            (Some(v), _) => matches!(v, "1" | "true"),
            (None, Some(f)) => f,
            (None, None) => matches!(a("b"), Some("1") | Some("true")),
        };
        let italic = matches!(a("i"), Some("1") | Some("true"));
        let underline = a("u").map(|u| u != "none").unwrap_or(false) || in_hlink;
        let strike = a("strike").map(|s| s != "noStrike").unwrap_or(false);
        let caps = a("cap") == Some("all");
        let spc = a("spc").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100.0;
        let baseline = a("baseline").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100000.0;
        let size = if baseline != 0.0 && chain.first().and_then(|n| n.attribute("sz")).is_none() {
            size * 0.67
        } else {
            size
        };

        // colour: first fill in chain; fontRef colour sits below explicit run/shape props
        let mut color = None;
        for i in 0..=chain.len() {
            // fontRef / table text colour sits between the shape's own props and inherited styles
            if i == boundary.min(chain.len()) && !in_hlink {
                if let Some(c) = tctx.force_color.or(tctx.font_ref_color) {
                    color = Some(c);
                    break;
                }
            }
            let Some(n) = chain.get(i) else { break };
            if let Some(f) = el(*n, "solidFill") {
                color = color::child_color(f, tctx.cc, None);
                break;
            }
            if el(*n, "noFill").is_some() {
                color = Some(Rgba { a: 0.0, ..Rgba::BLACK });
                break;
            }
            if let Some(g) = el(*n, "gradFill") {
                color = g
                    .descendants()
                    .find(|d| d.tag_name().name() == "gs")
                    .and_then(|gs| color::child_color(gs, tctx.cc, None));
                break;
            }
        }
        if in_hlink && chain.first().and_then(|n| el(*n, "solidFill")).is_none() {
            color = Some(tctx.cc.scheme_color("hlink"));
        }
        let color = color.unwrap_or_else(|| tctx.cc.scheme_color("tx1"));

        let theme_font = |s: &str, tf: &ThemeFonts| -> String {
            match s {
                "+mj-lt" => tf.major_latin.clone(),
                "+mn-lt" => tf.minor_latin.clone(),
                "+mj-ea" => tf.major_ea.clone(),
                "+mn-ea" => tf.minor_ea.clone(),
                "+mj-cs" => tf.major_latin.clone(),
                "+mn-cs" => tf.minor_latin.clone(),
                o => o.to_string(),
            }
        };
        let default_major = tctx.font_ref_major.unwrap_or(false);
        let latin = chain_child(chain, "latin")
            .and_then(|n| n.attribute("typeface"))
            .filter(|s| !s.is_empty())
            .map(|s| theme_font(s, tctx.fonts))
            .unwrap_or_else(|| if default_major { tctx.fonts.major_latin.clone() } else { tctx.fonts.minor_latin.clone() });
        let ea = chain_child(chain, "ea")
            .and_then(|n| n.attribute("typeface"))
            .filter(|s| !s.is_empty())
            .map(|s| theme_font(s, tctx.fonts))
            .unwrap_or_else(|| if default_major { tctx.fonts.major_ea.clone() } else { tctx.fonts.minor_ea.clone() });
        let latin = self.resolve_family(&latin);
        let ea = if ea.is_empty() { latin.clone() } else { self.resolve_family(&ea) };
        let highlight = chain.first().and_then(|n| el(*n, "highlight")).and_then(|h| color::child_color(h, tctx.cc, None));

        RunStyle { size, bold, italic, underline, strike, color, latin, ea, baseline, caps, spc, highlight }
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_para(
        &mut self,
        tctx: &TextCtx,
        p: Node,
        inner_w: f32,
        wrap: bool,
        font_scale: f32,
        ln_red: f32,
        autonum: &mut HashMap<usize, i32>,
    ) -> Option<ParaLayout> {
        let ppr = el(p, "pPr");
        let lvl = ppr.and_then(|n| n.attribute("lvl")).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(8);
        let lvl_name = format!("lvl{}pPr", lvl + 1);
        let mut pchain: Vec<Node> = Vec::new();
        let mut own_n = 0usize;
        if let Some(n) = ppr {
            pchain.push(n);
            own_n += 1;
        }
        for (li, l) in tctx.lst.iter().enumerate() {
            if let Some(n) = el(*l, &lvl_name) {
                pchain.push(n);
                if li == 0 && tctx.own_lst {
                    own_n += 1;
                }
            }
        }
        let pa = |a: &str| chain_attr(&pchain, a);
        let mar_l = pa("marL").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / EMU_PER_PT;
        let indent = pa("indent").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / EMU_PER_PT;
        let align = pa("algn").unwrap_or("l").to_string();

        // run default chain = defRPr of each paragraph-level node
        let def_chain: Vec<Node> = pchain.iter().filter_map(|n| el(*n, "defRPr")).collect();
        let own_def = pchain[..own_n].iter().filter(|n| el(**n, "defRPr").is_some()).count();

        // ---- collect runs
        let mut segs: Vec<Segment> = Vec::new();
        for r in p.children().filter(|c| c.is_element()) {
            let name = r.tag_name().name();
            if !matches!(name, "r" | "br" | "fld") {
                continue;
            }
            let rpr = el(r, "rPr");
            let mut chain = Vec::new();
            if let Some(n) = rpr {
                chain.push(n);
            }
            chain.extend(def_chain.iter().copied());
            let hlink = rpr.map(|n| el(n, "hlinkClick").is_some()).unwrap_or(false);
            let style = self.run_style(tctx, &chain, rpr.is_some() as usize + own_def, font_scale, hlink);
            let text = match name {
                "br" => "\n".to_string(),
                "fld" => {
                    if r.attribute("type") == Some("slidenum") {
                        tctx.slide_num.to_string()
                    } else {
                        el(r, "t").and_then(|t| t.text()).unwrap_or("").to_string()
                    }
                }
                _ => el(r, "t").map(|t| t.text().unwrap_or("").to_string()).unwrap_or_default(),
            };
            let text = if style.caps { text.to_uppercase() } else { text };
            let text = text.replace('\t', "    ").replace("\r\n", "\n").replace('\r', "\n");
            segs.push(Segment { text, style });
        }
        let empty = segs.iter().all(|s| s.text.is_empty());

        // end paragraph props for empty paragraphs
        let end_style = {
            let mut chain = Vec::new();
            let e = el(p, "endParaRPr");
            if let Some(n) = e {
                chain.push(n);
            }
            chain.extend(def_chain.iter().copied());
            self.run_style(tctx, &chain, e.is_some() as usize + own_def, font_scale, false)
        };
        if empty {
            segs.clear();
            segs.push(Segment { text: " ".to_string(), style: end_style.clone() });
        }

        // ---- bullet
        let mut bullet_out = None;
        if !empty {
            let bullet = self.parse_bullet(&pchain, tctx);
            let first_style = segs.iter().find(|s| !s.text.is_empty()).map(|s| s.style.clone()).unwrap_or(end_style.clone());
            let num_key = lvl;
            match &bullet {
                Bullet::Num { .. } => {}
                _ => {
                    // a non-numbered paragraph at this level resets numbering of deeper levels
                    autonum.retain(|k, _| *k < lvl);
                    autonum.remove(&lvl);
                }
            }
            let (text, font, color, pct, pts) = match bullet {
                Bullet::None => (None, None, None, 1.0, None),
                Bullet::Char { ch, font, color, size_pct, size_pts } => (Some(ch), font, color, size_pct, size_pts),
                Bullet::Num { scheme, start, font, color, size_pct, size_pts } => {
                    autonum.retain(|k, _| *k <= lvl);
                    let n = autonum.entry(num_key).or_insert(start - 1);
                    *n += 1;
                    (Some(format_autonum(&scheme, *n)), font, color, size_pct, size_pts)
                }
            };
            if let Some(t) = text {
                let mut st = first_style.clone();
                st.underline = false;
                st.strike = false;
                if let Some(f) = font {
                    let f = match f.as_str() {
                        "+mj-lt" => tctx.fonts.major_latin.clone(),
                        "+mn-lt" => tctx.fonts.minor_latin.clone(),
                        o => o.to_string(),
                    };
                    let resolved = self.resolve_family(&f);
                    st.latin = resolved.clone();
                    st.ea = resolved;
                }
                if let Some(c) = color {
                    st.color = c;
                }
                st.size = pts.unwrap_or(first_style.size * pct);
                // Map common Wingdings / Symbol bullets to unicode equivalents
                let t = map_symbol_bullet(&t, &st.latin);
                let bx = (mar_l + indent).max(0.0);
                bullet_out = Some((t, st, bx));
            }
        }

        // ---- build cosmic buffer
        let text_x = if bullet_out.is_some() || indent >= 0.0 { mar_l } else { (mar_l + indent).max(0.0) };
        let width = (inner_w - text_x).max(1.0);
        let max_size = segs.iter().map(|s| s.style.size).fold(1.0f32, f32::max);
        let mut buffer = Buffer::new(&mut self.fs, Metrics::new(max_size, max_size * 1.2));
        buffer.set_wrap(if wrap { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(if wrap { Some(width) } else { None }, None);

        let mut styles = Vec::new();
        let mut spans: Vec<(String, usize, RunStyle)> = Vec::new();
        for s in &segs {
            // split by script so East-Asian characters use the ea font
            let mut cur = String::new();
            let mut cur_ea: Option<bool> = None;
            for ch in s.text.chars() {
                let e = is_ea(ch);
                let e = if ch == ' ' || ch == '\u{2028}' { cur_ea.unwrap_or(e) } else { e };
                if cur_ea.is_some() && cur_ea != Some(e) && !cur.is_empty() {
                    spans.push((std::mem::take(&mut cur), cur_ea.unwrap() as usize, s.style.clone()));
                }
                cur_ea = Some(e);
                cur.push(ch);
            }
            if !cur.is_empty() {
                spans.push((cur, cur_ea.unwrap_or(false) as usize, s.style.clone()));
            }
        }
        for (_, _, st) in &spans {
            styles.push(st.clone());
        }
        let rich: Vec<(&str, Attrs)> = spans
            .iter()
            .enumerate()
            .map(|(i, (t, ea, st))| {
                let fam = if *ea == 1 { st.ea.as_str() } else { st.latin.as_str() };
                let mut a = Attrs::new()
                    .family(Family::Name(fam))
                    .weight(if st.bold { Weight::BOLD } else { Weight::NORMAL })
                    .style(if st.italic { Style::Italic } else { Style::Normal })
                    .metadata(i)
                    .metrics(Metrics::new(st.size, st.size * 1.2))
                    .cache_key_flags(CacheKeyFlags::DISABLE_HINTING);
                if st.spc != 0.0 {
                    a = a.letter_spacing(st.spc / st.size);
                }
                (t.as_str(), a)
            })
            .collect();
        let align_c = if align == "just" || align == "dist" { Some(cosmic_text::Align::Justified) } else { None };
        buffer.set_rich_text(rich, &Attrs::new(), Shaping::Advanced, align_c);
        buffer.shape_until_scroll(&mut self.fs, false);

        // ---- line metrics (PowerPoint style)
        let ln_spc_pct = chain_child(&pchain, "lnSpc").and_then(|n| el(n, "spcPct")).and_then(|n| attr_f(n, "val")).map(|v| v / 100000.0);
        let ln_spc_pts = chain_child(&pchain, "lnSpc").and_then(|n| el(n, "spcPts")).and_then(|n| attr_f(n, "val")).map(|v| v / 100.0);
        // find which chain node defines lnSpc to avoid mixing pct/pts from different levels
        let (ln_pct, ln_pts) = match (ln_spc_pct, ln_spc_pts) {
            (Some(p), Some(q)) => {
                let node = chain_child(&pchain, "lnSpc").unwrap();
                if el(node, "spcPct").is_some() { (Some(p), None) } else { (None, Some(q)) }
            }
            o => o,
        };
        let pct = (ln_pct.unwrap_or(1.0) - ln_red).max(0.1);

        let mut lines = Vec::new();
        let mut y = 0.0f32;
        let runs: Vec<(f32, Vec<(cosmic_text::fontdb::ID, Weight, f32)>)> = buffer
            .layout_runs()
            .map(|r| (r.line_w, r.glyphs.iter().map(|g| (g.font_id, g.font_weight, g.font_size)).collect()))
            .collect();
        for (line_w, gl) in runs {
            let (mut asc, mut desc) = (0.0f32, 0.0f32);
            for (id, w, sz) in &gl {
                let (a, d) = self.face_metrics(*id, *w);
                asc = asc.max(a * sz);
                desc = desc.max(d * sz);
            }
            if gl.is_empty() {
                asc = max_size * 0.95;
                desc = max_size * 0.25;
            }
            let (h, base) = if let Some(pts) = ln_pts {
                (pts, pts - desc)
            } else {
                let h = (asc + desc) * pct;
                // PowerPoint puts the extra (or reduced) space above the glyphs
                (h, h - desc)
            };
            lines.push(LineInfo { top: y, baseline: y + base, width: line_w });
            y += h;
        }
        let height = y;
        let first_size = segs.first().map(|s| s.style.size).unwrap_or(18.0);
        let spacing = |name: &str| -> f32 {
            chain_child(&pchain, name)
                .map(|n| {
                    if let Some(p) = el(n, "spcPct").and_then(|n| attr_f(n, "val")) {
                        // percentage of the line (font size * 1.2)
                        p / 100000.0 * first_size * 1.2
                    } else if let Some(p) = el(n, "spcPts").and_then(|n| attr_f(n, "val")) {
                        p / 100.0
                    } else {
                        0.0
                    }
                })
                .unwrap_or(0.0)
        };
        let space_before = spacing("spcBef");
        let space_after = spacing("spcAft");

        Some(ParaLayout {
            buffer,
            styles,
            x_offset: text_x,
            width,
            align,
            lines,
            space_before,
            space_after,
            height,
            bullet: bullet_out,
            empty,
        })
    }

    fn parse_bullet(&self, pchain: &[Node], tctx: &TextCtx) -> Bullet {
        // the first chain node that specifies a bullet type decides
        let mut kind = None;
        for n in pchain {
            for c in n.children().filter(|c| c.is_element()) {
                match c.tag_name().name() {
                    "buNone" | "buChar" | "buAutoNum" | "buBlip" => {
                        kind = Some(c);
                        break;
                    }
                    _ => {}
                }
            }
            if kind.is_some() {
                break;
            }
        }
        let Some(k) = kind else { return Bullet::None };
        let font = chain_child(pchain, "buFont").and_then(|n| n.attribute("typeface")).map(|s| s.to_string());
        let color = chain_child(pchain, "buClr").and_then(|n| color::child_color(n, tctx.cc, None));
        // buClrTx / buFontTx mean "follow text"; they appear before buClr in priority if present first.
        let color = if pchain.iter().position(|n| el(*n, "buClrTx").is_some()) < pchain.iter().position(|n| el(*n, "buClr").is_some())
            && pchain.iter().any(|n| el(*n, "buClrTx").is_some())
        {
            None
        } else {
            color
        };
        let size_pct = chain_child(pchain, "buSzPct").and_then(|n| attr_f(n, "val")).map(|v| v / 100000.0).unwrap_or(1.0);
        let size_pts = chain_child(pchain, "buSzPts").and_then(|n| attr_f(n, "val")).map(|v| v / 100.0);
        match k.tag_name().name() {
            "buChar" => Bullet::Char { ch: k.attribute("char").unwrap_or("•").to_string(), font, color, size_pct, size_pts },
            "buAutoNum" => Bullet::Num {
                scheme: k.attribute("type").unwrap_or("arabicPeriod").to_string(),
                start: k.attribute("startAt").and_then(|v| v.parse().ok()).unwrap_or(1),
                font,
                color,
                size_pct,
                size_pts,
            },
            "buBlip" => Bullet::Char { ch: "•".to_string(), font: None, color, size_pct, size_pts },
            _ => Bullet::None,
        }
    }

    fn draw_para(&mut self, p: &ParaLayout, x0: f32, y0: f32, xf: Transform, pm: &mut Pixmap) {
        let line_offsets: Vec<f32> = p
            .lines
            .iter()
            .map(|l| match p.align.as_str() {
                "ctr" => (p.width - l.width) / 2.0,
                "r" => p.width - l.width,
                _ => 0.0,
            })
            .collect();

        // bullet
        if let Some((t, st, bx)) = &p.bullet {
            if let Some(first) = p.lines.first() {
                self.draw_string(t, st, x0 + bx, y0 + first.baseline, xf, pm);
            }
        }
        if p.empty {
            return;
        }

        struct G {
            key: CacheKey,
            x: f32,
            y: f32,
            meta: usize,
            w: f32,
            synth_bold: bool,
        }
        let mut glyphs: Vec<(usize, G)> = Vec::new();
        for (li, run) in p.buffer.layout_runs().enumerate() {
            let Some(line) = p.lines.get(li) else { break };
            let lx = x0 + p.x_offset + line_offsets[li];
            for g in run.glyphs.iter() {
                let st = &p.styles[g.metadata];
                let (key, _, _) = CacheKey::new(
                    g.font_id,
                    g.glyph_id,
                    g.font_size,
                    (0.0, 0.0),
                    g.font_weight,
                    g.cache_key_flags | CacheKeyFlags::DISABLE_HINTING,
                );
                let synth_bold = st.bold
                    && self.fs.db().face(g.font_id).map(|f| f.weight.0 < 600).unwrap_or(false);
                glyphs.push((
                    li,
                    G {
                        key,
                        x: lx + g.x + g.font_size * g.x_offset,
                        y: y0 + line.baseline - g.font_size * g.y_offset - st.baseline * st.size,
                        meta: g.metadata,
                        w: g.w,
                        synth_bold,
                    },
                ));
            }
        }

        // highlights first
        for (_, g) in &glyphs {
            let st = &p.styles[g.meta];
            if let Some(h) = st.highlight {
                if let Some(r) = tiny_skia::Rect::from_xywh(g.x, g.y - st.size * 0.95, g.w, st.size * 1.2) {
                    let mut paint = Paint::default();
                    paint.set_color(h.to_skia());
                    pm.fill_rect(r, &paint, xf, None);
                }
            }
        }

        for (_, g) in &glyphs {
            let st = &p.styles[g.meta];
            if st.color.a <= 0.0 {
                continue;
            }
            let Some(cmds) = self.swash.get_outline_commands(&mut self.fs, g.key) else { continue };
            if let Some(path) = outline_to_path(cmds, g.x, g.y) {
                let mut paint = Paint::default();
                paint.set_color(st.color.to_skia());
                paint.anti_alias = true;
                pm.fill_path(&path, &paint, FillRule::Winding, xf, None);
                if g.synth_bold {
                    let stroke = Stroke { width: st.size * 0.035, ..Default::default() };
                    pm.stroke_path(&path, &paint, &stroke, xf, None);
                }
            }
        }

        // underline / strike: contiguous glyph spans per line & style
        let mut i = 0;
        while i < glyphs.len() {
            let (li, g) = &glyphs[i];
            let st = &p.styles[g.meta];
            if !(st.underline || st.strike) {
                i += 1;
                continue;
            }
            let x_start = g.x;
            let mut x_end = g.x + g.w;
            let mut j = i + 1;
            while j < glyphs.len() && glyphs[j].0 == *li && {
                let s2 = &p.styles[glyphs[j].1.meta];
                s2.underline == st.underline && s2.strike == st.strike && s2.color == st.color
            } {
                x_end = glyphs[j].1.x + glyphs[j].1.w;
                j += 1;
            }
            let base = p.lines[*li].baseline + y0;
            let th = (st.size * 0.06).max(0.5);
            let mut paint = Paint::default();
            paint.set_color(st.color.to_skia());
            if st.underline {
                if let Some(r) = tiny_skia::Rect::from_xywh(x_start, base + st.size * 0.1, x_end - x_start, th) {
                    pm.fill_rect(r, &paint, xf, None);
                }
            }
            if st.strike {
                if let Some(r) = tiny_skia::Rect::from_xywh(x_start, base - st.size * 0.3, x_end - x_start, th) {
                    pm.fill_rect(r, &paint, xf, None);
                }
            }
            i = j;
        }
    }

    fn draw_string(&mut self, t: &str, st: &RunStyle, x: f32, baseline: f32, xf: Transform, pm: &mut Pixmap) {
        let mut buffer = Buffer::new(&mut self.fs, Metrics::new(st.size, st.size * 1.2));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        let a = Attrs::new()
            .family(Family::Name(&st.latin))
            .weight(if st.bold { Weight::BOLD } else { Weight::NORMAL })
            .metrics(Metrics::new(st.size, st.size * 1.2))
            .cache_key_flags(CacheKeyFlags::DISABLE_HINTING);
        buffer.set_text(t, &a, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fs, false);
        let glyphs: Vec<_> = buffer
            .layout_runs()
            .take(1)
            .flat_map(|r| r.glyphs.iter().map(|g| (g.font_id, g.glyph_id, g.font_size, g.x, g.font_weight, g.cache_key_flags)).collect::<Vec<_>>())
            .collect();
        for (fid, gid, fsz, gx, fw, fl) in glyphs {
            let (key, _, _) = CacheKey::new(fid, gid, fsz, (0.0, 0.0), fw, fl | CacheKeyFlags::DISABLE_HINTING);
            let Some(cmds) = self.swash.get_outline_commands(&mut self.fs, key) else { continue };
            if let Some(path) = outline_to_path(cmds, x + gx, baseline) {
                let mut paint = Paint::default();
                paint.set_color(st.color.to_skia());
                pm.fill_path(&path, &paint, FillRule::Winding, xf, None);
            }
        }
    }
}

fn outline_to_path(cmds: &[swash::zeno::Command], ox: f32, oy: f32) -> Option<tiny_skia::Path> {
    use swash::zeno::Command;
    let mut pb = PathBuilder::new();
    for c in cmds {
        match c {
            Command::MoveTo(p) => pb.move_to(ox + p.x, oy - p.y),
            Command::LineTo(p) => pb.line_to(ox + p.x, oy - p.y),
            Command::CurveTo(a, b, p) => pb.cubic_to(ox + a.x, oy - a.y, ox + b.x, oy - b.y, ox + p.x, oy - p.y),
            Command::QuadTo(a, p) => pb.quad_to(ox + a.x, oy - a.y, ox + p.x, oy - p.y),
            Command::Close => pb.close(),
        }
    }
    pb.finish()
}

/// Read usWinAscent/usWinDescent from the OS/2 table.
fn os2_win_metrics(data: &[u8]) -> Option<(f32, f32)> {
    let face = ttf_parser_lite::find_table(data, b"OS/2")?;
    if face.len() < 78 {
        return None;
    }
    let asc = u16::from_be_bytes([face[74], face[75]]) as f32;
    let desc = u16::from_be_bytes([face[76], face[77]]) as f32;
    if asc + desc <= 0.0 {
        return None;
    }
    Some((asc, desc))
}

mod ttf_parser_lite {
    /// Locate a table in a TrueType/OpenType font (first face of a collection).
    pub fn find_table<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        let rd32 = |o: usize| -> Option<u32> { Some(u32::from_be_bytes(data.get(o..o + 4)?.try_into().ok()?)) };
        let rd16 = |o: usize| -> Option<u16> { Some(u16::from_be_bytes(data.get(o..o + 2)?.try_into().ok()?)) };
        let mut base = 0usize;
        if data.get(0..4)? == b"ttcf" {
            base = rd32(12)? as usize;
        }
        let n = rd16(base + 4)? as usize;
        for i in 0..n {
            let rec = base + 12 + i * 16;
            if data.get(rec..rec + 4)? == tag {
                let off = rd32(rec + 8)? as usize;
                let len = rd32(rec + 12)? as usize;
                return data.get(off..off + len);
            }
        }
        None
    }
}

fn map_symbol_bullet(t: &str, font: &str) -> String {
    let _ = font;
    t.chars()
        .map(|c| match c as u32 {
            // Wingdings
            0xF0A7 | 0xA7 if font_is_symbolic(font) => '▪',
            0xF0D8 | 0xD8 if font_is_symbolic(font) => '➢',
            0xF0FC | 0xFC if font_is_symbolic(font) => '✓',
            0xF076 | 0x76 if font_is_symbolic(font) => '❖',
            0xF06E | 0x6E if font_is_symbolic(font) => '■',
            0xF071 | 0x71 if font_is_symbolic(font) => '❑',
            0xF0B7 | 0xB7 if font_is_symbolic(font) => '•',
            0xF0E0 | 0xE0 if font_is_symbolic(font) => '➔',
            0xF0A8 | 0xA8 if font_is_symbolic(font) => '◆',
            0xF06C | 0x6C if font_is_symbolic(font) => '●',
            0xF0F0..=0xF0FF => '•',
            0xF000..=0xF0FF => char::from_u32(c as u32 - 0xF000).unwrap_or('•'),
            _ => c,
        })
        .collect()
}

fn font_is_symbolic(f: &str) -> bool {
    let f = f.to_ascii_lowercase();
    f.contains("wingdings") || f.contains("symbol") || f.contains("webdings")
}

fn format_autonum(scheme: &str, n: i32) -> String {
    let alpha = |n: i32, upper: bool| {
        let mut s = String::new();
        let mut k = n.max(1);
        while k > 0 {
            k -= 1;
            let c = (b'a' + (k % 26) as u8) as char;
            s.insert(0, c);
            k /= 26;
        }
        if upper { s.to_uppercase() } else { s }
    };
    let roman = |n: i32, upper: bool| {
        let table = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
        let mut k = n.max(1);
        let mut s = String::new();
        for (v, r) in table {
            while k >= v {
                s.push_str(r);
                k -= v;
            }
        }
        if upper { s.to_uppercase() } else { s }
    };
    let circled = |n: i32| char::from_u32(0x2460 + (n - 1).clamp(0, 19) as u32).map(|c| c.to_string()).unwrap_or_default();
    let base = if scheme.starts_with("alphaLc") {
        alpha(n, false)
    } else if scheme.starts_with("alphaUc") {
        alpha(n, true)
    } else if scheme.starts_with("romanLc") {
        roman(n, false)
    } else if scheme.starts_with("romanUc") {
        roman(n, true)
    } else if scheme.starts_with("circleNum") {
        return circled(n);
    } else {
        n.to_string()
    };
    if scheme.ends_with("ParenBoth") {
        format!("({base})")
    } else if scheme.ends_with("ParenR") {
        format!("{base})")
    } else if scheme.ends_with("Plain") {
        base
    } else {
        format!("{base}.")
    }
}
