//! Basic chart rendering from the cached values stored in chart parts (c:chartSpace).

use crate::color::{self, ColorCtx, Rgba};
use crate::pkg::Package;
use crate::render::{attr_f, el, Renderer};
use crate::text::{ThemeFonts, EMU_PER_PT};
use roxmltree::{Document, Node};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

struct Series {
    name: String,
    cats: Vec<String>,
    vals: Vec<Option<f64>>,
    xvals: Vec<f64>,
    fill: Option<Rgba>,
    line: Option<Rgba>,
    line_w: Option<f32>,
    no_fill: bool,
    no_line: bool,
    marker: bool,
    pt_fill: Vec<(usize, Rgba)>,
    idx: usize,
}

fn cache_strs(n: Option<Node>) -> Vec<String> {
    let Some(n) = n else { return vec![] };
    let cache = n.descendants().find(|d| matches!(d.tag_name().name(), "strCache" | "numCache" | "strLit" | "numLit"));
    let Some(cache) = cache else { return vec![] };
    let count = el(cache, "ptCount").and_then(|p| attr_f(p, "val")).unwrap_or(0.0) as usize;
    let mut out = vec![String::new(); count];
    for pt in cache.children().filter(|c| c.tag_name().name() == "pt") {
        let i = pt.attribute("idx").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
        let v = el(pt, "v").and_then(|v| v.text()).unwrap_or("").to_string();
        if i >= out.len() {
            out.resize(i + 1, String::new());
        }
        out[i] = v;
    }
    // multi-level categories: use the first level
    if out.is_empty() {
        if let Some(lvl) = n.descendants().find(|d| d.tag_name().name() == "lvl") {
            out = lvl.children().filter(|c| c.tag_name().name() == "pt").map(|pt| el(pt, "v").and_then(|v| v.text()).unwrap_or("").to_string()).collect();
        }
    }
    out
}

fn sp_colors(sppr: Option<Node>, cc: &ColorCtx) -> (Option<Rgba>, Option<Rgba>, Option<f32>, bool, bool) {
    let Some(s) = sppr else { return (None, None, None, false, false) };
    let fill = el(s, "solidFill").and_then(|f| color::child_color(f, cc, None)).or_else(|| {
        el(s, "gradFill").and_then(|g| g.descendants().find(|d| d.tag_name().name() == "gs")).and_then(|gs| color::child_color(gs, cc, None))
    });
    let no_fill = el(s, "noFill").is_some();
    let ln = el(s, "ln");
    let line = ln.and_then(|l| el(l, "solidFill")).and_then(|f| color::child_color(f, cc, None));
    let no_line = ln.map(|l| el(l, "noFill").is_some()).unwrap_or(false);
    let lw = ln.and_then(|l| attr_f(l, "w"));
    (fill, line, lw, no_fill, no_line)
}

fn accent(cc: &ColorCtx, i: usize) -> Rgba {
    let base = cc.scheme_color(&format!("accent{}", i % 6 + 1));
    let round = i / 6;
    if round == 0 {
        base
    } else {
        // darker / lighter variants as Office does
        let f = if round % 2 == 1 { 0.6 } else { 1.0 };
        if f < 1.0 { base.scale_rgb(f) } else { Rgba { r: base.r + (1.0 - base.r) * 0.4, g: base.g + (1.0 - base.g) * 0.4, b: base.b + (1.0 - base.b) * 0.4, a: 1.0 } }
    }
}

fn rich_text(n: Node) -> String {
    let mut s = String::new();
    for p in n.descendants().filter(|d| d.tag_name().name() == "p") {
        if !s.is_empty() {
            s.push(' ');
        }
        for t in p.descendants().filter(|d| d.tag_name().name() == "t") {
            s.push_str(t.text().unwrap_or(""));
        }
    }
    s
}

fn def_size(n: Option<Node>) -> Option<f32> {
    n?.descendants().find(|d| d.tag_name().name() == "defRPr" || d.tag_name().name() == "rPr").and_then(|d| attr_f(d, "sz")).map(|v| v / 100.0)
}

fn nice_axis(min: f64, max: f64) -> (f64, f64, f64) {
    let (mut lo, mut hi) = (min.min(0.0), max.max(0.0));
    if (hi - lo).abs() < 1e-12 {
        hi = lo + 1.0;
    }
    let raw = (hi - lo) / 5.0;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let step = if norm <= 1.0 { 1.0 } else if norm <= 2.0 { 2.0 } else if norm <= 2.5 { 2.5 } else if norm <= 5.0 { 5.0 } else { 10.0 } * mag;
    lo = (lo / step).floor() * step;
    hi = (hi / step).ceil() * step;
    if hi <= max {
        // headroom like Excel when the max sits exactly on a tick
        if max > 0.0 && (hi - max).abs() < step * 0.05 {
            hi += step;
        }
    }
    (lo, hi, step)
}

fn fmt_num(v: f64, step: f64, pct: bool) -> String {
    if pct {
        let p = v * 100.0;
        return format!("{}%", trim_num(p, step * 100.0));
    }
    trim_num(v, step)
}

fn trim_num(v: f64, step: f64) -> String {
    let dec = if step >= 1.0 || step == 0.0 { 0 } else { (-step.log10()).ceil() as usize };
    let s = format!("{:.*}", dec, v);
    if s == "-0" { "0".into() } else { s }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_chart(r: &mut Renderer, pkg: &Package, cc: &ColorCtx, fonts: &ThemeFonts, part: &str, rect: (f32, f32, f32, f32), xf: Transform, pm: &mut Pixmap) {
    let Some(xml) = pkg.text(part) else { return };
    let Ok(doc) = Document::parse(&xml) else { return };
    let space = doc.root_element();
    let Some(chart) = el(space, "chart") else { return };
    let Some(plot) = el(chart, "plotArea") else { return };
    let (x, y, w, h) = rect;
    let ext = xf.pre_translate(x, y);
    let font = fonts.minor_latin.clone();
    let text_col = {
        let mut c = cc.scheme_color("tx1");
        let (hh, s, l) = color::rgb_to_hsl(c.r, c.g, c.b);
        let (r2, g2, b2) = color::hsl_to_rgb(hh, s, (l * 0.65 + 0.35).min(1.0));
        c.r = r2;
        c.g = g2;
        c.b = b2;
        c
    };
    let grid_col = {
        let c = cc.scheme_color("tx1");
        let (hh, s, l) = color::rgb_to_hsl(c.r, c.g, c.b);
        let (r2, g2, b2) = color::hsl_to_rgb(hh, s, (l * 0.15 + 0.85).min(1.0));
        Rgba { r: r2, g: g2, b: b2, a: 1.0 }
    };
    let base_size = def_size(el(space, "txPr")).unwrap_or(10.0);
    let label_size = base_size.max(1.0) * if el(space, "txPr").is_some() { 1.0 } else { 1.2 } * 0.998;

    // chart area
    let (cfill, cline, _, _, _) = sp_colors(el(space, "spPr"), cc);
    if let Some(f) = cfill {
        fill_rect(pm, 0.0, 0.0, w, h, f, ext);
    }
    if let Some(l) = cline {
        stroke_rect(pm, 0.0, 0.0, w, h, l, 9525.0, ext);
    }

    // collect series
    let types: Vec<Node> = plot.children().filter(|c| c.is_element() && c.tag_name().name().ends_with("Chart")).collect();
    let mut all_series: Vec<(Node, Vec<Series>)> = Vec::new();
    for t in &types {
        let mut ss = Vec::new();
        for s in t.children().filter(|c| c.tag_name().name() == "ser") {
            let idx = el(s, "idx").and_then(|i| attr_f(i, "val")).unwrap_or(ss.len() as f32) as usize;
            let name = el(s, "tx").map(|t| cache_strs(Some(t)).join(" ")).filter(|s| !s.is_empty()).or_else(|| el(s, "tx").and_then(|t| el(t, "v")).and_then(|v| v.text()).map(|s| s.to_string())).unwrap_or_else(|| format!("系列{}", idx + 1));
            let cats = cache_strs(el(s, "cat").or_else(|| el(s, "xVal")));
            let vals: Vec<Option<f64>> = cache_strs(el(s, "val").or_else(|| el(s, "yVal"))).iter().map(|v| v.parse::<f64>().ok()).collect();
            let xvals: Vec<f64> = cache_strs(el(s, "xVal")).iter().map(|v| v.parse::<f64>().unwrap_or(0.0)).collect();
            let (fill, line, line_w, no_fill, no_line) = sp_colors(el(s, "spPr"), cc);
            let marker = el(s, "marker").and_then(|m| el(m, "symbol")).and_then(|sy| sy.attribute("val")).map(|v| v != "none").unwrap_or(el(*t, "marker").and_then(|m| m.attribute("val")).map(|v| v == "1").unwrap_or(false));
            let pt_fill = s
                .children()
                .filter(|c| c.tag_name().name() == "dPt")
                .filter_map(|d| {
                    let i = el(d, "idx").and_then(|i| attr_f(i, "val"))? as usize;
                    let (f, _, _, _, _) = sp_colors(el(d, "spPr"), cc);
                    Some((i, f?))
                })
                .collect();
            ss.push(Series { name, cats, vals, xvals, fill, line, line_w, no_fill, no_line, marker, pt_fill, idx });
        }
        all_series.push((*t, ss));
    }
    let Some((first_t, first_s)) = all_series.first() else { return };
    let first_kind = first_t.tag_name().name();
    let is_pie = matches!(first_kind, "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart");

    // title
    let mut top = h * 0.03;
    let title_node = el(chart, "title");
    let auto_deleted = el(chart, "autoTitleDeleted").and_then(|a| a.attribute("val")).map(|v| v == "1" || v == "true").unwrap_or(false);
    let title_text = if let Some(t) = title_node {
        el(t, "tx").map(rich_text).filter(|s| !s.is_empty()).or_else(|| {
            let n: usize = all_series.iter().map(|s| s.1.len()).sum();
            Some(if n == 1 { first_s[0].name.clone() } else { "グラフ タイトル".to_string() })
        })
    } else if !auto_deleted && all_series.iter().map(|s| s.1.len()).sum::<usize>() == 1 {
        Some(first_s[0].name.clone())
    } else {
        None
    };
    if let Some(t) = title_text {
        let sz = def_size(title_node.and_then(|t| el(t, "tx"))).or(def_size(title_node.and_then(|t| el(t, "txPr")))).unwrap_or(label_size * 1.55);
        let bold = title_node.and_then(|t| t.descendants().find(|d| d.tag_name().name() == "defRPr")).and_then(|d| d.attribute("b")).map(|b| b == "1").unwrap_or(false);
        r.text.simple_text(&t, sz, bold, text_col, &font, w / 2.0 / EMU_PER_PT, (top + sz * 0.7 * EMU_PER_PT) / EMU_PER_PT, 0.5, 0.0, ext, Some(pm));
        top += sz * 1.6 * EMU_PER_PT;
    }

    // legend
    let legend = el(chart, "legend");
    let legend_pos = legend.and_then(|l| el(l, "legendPos")).and_then(|p| p.attribute("val")).unwrap_or("r");
    let legend_entries: Vec<(String, Rgba, bool)> = if legend.is_some() {
        if is_pie {
            let s = &first_s[0];
            s.cats.iter().enumerate().map(|(i, c)| (c.clone(), s.pt_fill.iter().find(|p| p.0 == i).map(|p| p.1).unwrap_or(accent(cc, i)), false)).collect()
        } else {
            all_series
                .iter()
                .flat_map(|(t, ss)| {
                    let is_line = t.tag_name().name().starts_with("line") || t.tag_name().name() == "scatterChart";
                    ss.iter().map(move |s| (s.name.clone(), if is_line { s.line.unwrap_or(accent(cc, s.idx)) } else { s.fill.unwrap_or(accent(cc, s.idx)) }, is_line)).collect::<Vec<_>>()
                })
                .collect()
        }
    } else {
        vec![]
    };
    let lsize = def_size(legend.and_then(|l| el(l, "txPr"))).unwrap_or(label_size);
    let (mut pl, mut pt, mut pr, mut pb) = (w * 0.04, top.max(h * 0.05), w - w * 0.04, h - h * 0.04);
    if !legend_entries.is_empty() {
        let widths: Vec<f32> = legend_entries.iter().map(|e| r.text.simple_text(&e.0, lsize, false, text_col, &font, 0.0, 0.0, 0.0, 0.0, ext, None) * EMU_PER_PT).collect();
        let sw = lsize * 0.8 * EMU_PER_PT;
        let gap = lsize * 0.6 * EMU_PER_PT;
        let row_h = lsize * 1.5 * EMU_PER_PT;
        match legend_pos {
            "r" | "l" => {
                let col_w = widths.iter().fold(0.0f32, |a, b| a.max(*b)) + sw + gap;
                let total = row_h * legend_entries.len() as f32;
                let lx = if legend_pos == "r" { w - col_w - w * 0.03 } else { w * 0.03 };
                let mut ly = (h - total) / 2.0;
                for (e, _) in legend_entries.iter().zip(&widths) {
                    draw_legend_entry(r, pm, ext, lx, ly + row_h / 2.0, e, sw, gap, lsize, text_col, &font);
                    ly += row_h;
                }
                if legend_pos == "r" { pr = lx - gap } else { pl = lx + col_w + gap }
            }
            _ => {
                let total: f32 = widths.iter().map(|w| w + sw + gap * 2.0).sum();
                let mut lx = (w - total) / 2.0;
                let ly = if legend_pos == "t" { top + row_h / 2.0 } else { h - row_h };
                for (e, ew) in legend_entries.iter().zip(&widths) {
                    draw_legend_entry(r, pm, ext, lx, ly, e, sw, gap, lsize, text_col, &font);
                    lx += ew + sw + gap * 2.0;
                }
                if legend_pos == "t" { pt += row_h * 1.3 } else { pb = h - row_h * 1.8 }
            }
        }
    }

    if is_pie {
        let s = &first_s[0];
        let total: f64 = s.vals.iter().flatten().map(|v| v.abs()).sum();
        if total <= 0.0 {
            return;
        }
        let cx = (pl + pr) / 2.0;
        let cy = (pt + pb) / 2.0;
        let rad = ((pr - pl).min(pb - pt) / 2.0) * 0.95;
        let hole = if first_kind == "doughnutChart" { el(*first_t, "holeSize").and_then(|h| attr_f(h, "val")).unwrap_or(50.0) / 100.0 } else { 0.0 };
        let first_ang = el(*first_t, "firstSliceAng").and_then(|a| attr_f(a, "val")).unwrap_or(0.0);
        let mut a0 = first_ang - 90.0;
        let show_val = has_dlbl(*first_t, s, "showVal");
        let show_pct = has_dlbl(*first_t, s, "showPercent");
        for (i, v) in s.vals.iter().enumerate() {
            let v = v.unwrap_or(0.0).abs();
            let sweep = (v / total * 360.0) as f32;
            let col = s.pt_fill.iter().find(|p| p.0 == i).map(|p| p.1).unwrap_or(accent(cc, i));
            if let Some(path) = wedge(cx, cy, rad, rad * hole, a0, sweep) {
                let mut paint = Paint { anti_alias: true, ..Default::default() };
                paint.set_color(col.to_skia());
                pm.fill_path(&path, &paint, FillRule::EvenOdd, ext, None);
                paint.set_color(cc.scheme_color("bg1").to_skia());
                pm.stroke_path(&path, &paint, &Stroke { width: 19050.0, line_join: LineJoin::Round, ..Default::default() }, ext, None);
            }
            if show_val || show_pct {
                let mid = (a0 + sweep / 2.0).to_radians();
                let rr = if hole > 0.0 { rad * (1.0 + hole) / 2.0 } else { rad * 0.65 };
                let lx = cx + rr * mid.cos();
                let ly = cy + rr * mid.sin();
                let txt = if show_pct { format!("{:.0}%", v / total * 100.0) } else { trim_num(v, 1.0) };
                r.text.simple_text(&txt, label_size, false, Rgba::WHITE, &font, lx / EMU_PER_PT, ly / EMU_PER_PT, 0.5, 0.0, ext, Some(pm));
            }
            a0 += sweep;
        }
        return;
    }

    // ---------- axes charts
    let ncat = all_series.iter().flat_map(|(_, ss)| ss.iter().map(|s| s.vals.len().max(s.cats.len()))).max().unwrap_or(0);
    if ncat == 0 {
        return;
    }
    let cats: Vec<String> = all_series.iter().flat_map(|(_, ss)| ss.iter()).map(|s| s.cats.clone()).find(|c| !c.is_empty()).unwrap_or_else(|| (1..=ncat).map(|i| i.to_string()).collect());
    let horizontal = el(*first_t, "barDir").and_then(|b| b.attribute("val")) == Some("bar");
    let grouping = |t: &Node| el(*t, "grouping").and_then(|g| g.attribute("val")).unwrap_or("clustered").to_string();
    let scatter = first_kind == "scatterChart";

    // value range
    let (mut vmin, mut vmax) = (f64::MAX, f64::MIN);
    for (t, ss) in &all_series {
        let g = grouping(t);
        if g == "stacked" || g == "percentStacked" {
            for i in 0..ncat {
                let (mut pos, mut neg) = (0.0, 0.0);
                for s in ss {
                    let v = s.vals.get(i).copied().flatten().unwrap_or(0.0);
                    if v >= 0.0 { pos += v } else { neg += v }
                }
                if g == "percentStacked" {
                    vmin = vmin.min(0.0);
                    vmax = vmax.max(1.0);
                } else {
                    vmin = vmin.min(neg);
                    vmax = vmax.max(pos);
                }
            }
        } else {
            for s in ss {
                for v in s.vals.iter().flatten() {
                    vmin = vmin.min(*v);
                    vmax = vmax.max(*v);
                }
            }
        }
    }
    if vmin > vmax {
        return;
    }
    let val_ax = el(plot, "valAx");
    let scaling = val_ax.and_then(|a| el(a, "scaling"));
    let (mut lo, mut hi, mut step) = nice_axis(vmin, vmax);
    if let Some(v) = scaling.and_then(|s| el(s, "min")).and_then(|m| attr_f(m, "val")) {
        lo = v as f64;
    }
    if let Some(v) = scaling.and_then(|s| el(s, "max")).and_then(|m| attr_f(m, "val")) {
        hi = v as f64;
    }
    if let Some(v) = val_ax.and_then(|a| el(a, "majorUnit")).and_then(|m| attr_f(m, "val")) {
        step = v as f64;
    }
    let pct_fmt = all_series.iter().any(|(t, _)| grouping(t) == "percentStacked")
        || val_ax.and_then(|a| el(a, "numFmt")).and_then(|n| n.attribute("formatCode")).map(|f| f.contains('%')).unwrap_or(false);
    let val_deleted = val_ax.and_then(|a| el(a, "delete")).and_then(|d| d.attribute("val")).map(|v| v == "1").unwrap_or(false);
    let cat_ax = el(plot, "catAx").or_else(|| el(plot, "dateAx"));
    let cat_deleted = cat_ax.and_then(|a| el(a, "delete")).and_then(|d| d.attribute("val")).map(|v| v == "1").unwrap_or(false);
    let gridlines = val_ax.map(|a| el(a, "majorGridlines").is_some()).unwrap_or(true);

    // label space
    let mut ticks = Vec::new();
    let mut tv = lo;
    while tv <= hi + step * 1e-6 && ticks.len() < 50 {
        ticks.push(tv);
        tv += step;
    }
    let tick_labels: Vec<String> = ticks.iter().map(|v| fmt_num(*v, step, pct_fmt)).collect();
    let max_tick_w = tick_labels.iter().map(|t| r.text.simple_text(t, label_size, false, text_col, &font, 0.0, 0.0, 0.0, 0.0, ext, None)).fold(0.0f32, f32::max) * EMU_PER_PT;
    let max_cat_w = cats.iter().map(|t| r.text.simple_text(t, label_size, false, text_col, &font, 0.0, 0.0, 0.0, 0.0, ext, None)).fold(0.0f32, f32::max) * EMU_PER_PT;
    let lab_h = label_size * 1.6 * EMU_PER_PT;
    if horizontal {
        if !cat_deleted {
            pl += max_cat_w + label_size * 0.5 * EMU_PER_PT;
        }
        if !val_deleted {
            pb -= lab_h;
        }
    } else {
        if !val_deleted {
            pl += max_tick_w + label_size * 0.5 * EMU_PER_PT;
        }
        if !cat_deleted {
            pb -= lab_h;
        }
    }
    let (pw, ph) = ((pr - pl).max(1.0), (pb - pt).max(1.0));
    let vpos = |v: f64| -> f32 {
        let f = ((v - lo) / (hi - lo)) as f32;
        if horizontal { pl + f * pw } else { pb - f * ph }
    };
    let cat_len = if horizontal { ph } else { pw };
    let cat_w = cat_len / ncat as f32;
    let cat_pos = |i: usize| -> f32 {
        if horizontal { pb - (i as f32 + 0.5) * cat_w } else { pl + (i as f32 + 0.5) * cat_w }
    };

    // gridlines + tick labels
    for (v, lab) in ticks.iter().zip(&tick_labels) {
        let p = vpos(*v);
        if gridlines {
            if horizontal { line(pm, p, pt, p, pb, grid_col, 9525.0, ext) } else { line(pm, pl, p, pr, p, grid_col, 9525.0, ext) }
        }
        if !val_deleted {
            if horizontal {
                r.text.simple_text(lab, label_size, false, text_col, &font, p / EMU_PER_PT, (pb + lab_h / 2.0) / EMU_PER_PT, 0.5, 0.0, ext, Some(pm));
            } else {
                r.text.simple_text(lab, label_size, false, text_col, &font, (pl - label_size * 0.4 * EMU_PER_PT) / EMU_PER_PT, p / EMU_PER_PT, 1.0, 0.0, ext, Some(pm));
            }
        }
    }
    // category labels
    if !cat_deleted {
        let step_lab = if !horizontal && max_cat_w > cat_w * 1.05 { ((max_cat_w / cat_w).ceil() as usize).max(1) } else { 1 };
        for (i, c) in cats.iter().enumerate().take(ncat) {
            if i % step_lab != 0 {
                continue;
            }
            let p = cat_pos(i);
            if horizontal {
                r.text.simple_text(c, label_size, false, text_col, &font, (pl - label_size * 0.4 * EMU_PER_PT) / EMU_PER_PT, p / EMU_PER_PT, 1.0, 0.0, ext, Some(pm));
            } else {
                r.text.simple_text(c, label_size, false, text_col, &font, p / EMU_PER_PT, (pb + lab_h / 2.0) / EMU_PER_PT, 0.5, 0.0, ext, Some(pm));
            }
        }
    }

    // series
    for (t, ss) in &all_series {
        let kind = t.tag_name().name();
        let g = grouping(t);
        let stacked = g == "stacked" || g == "percentStacked";
        let pctst = g == "percentStacked";
        let totals: Vec<f64> = (0..ncat).map(|i| ss.iter().map(|s| s.vals.get(i).copied().flatten().unwrap_or(0.0).abs()).sum::<f64>().max(1e-12)).collect();
        match kind {
            "barChart" | "bar3DChart" => {
                let gap = el(*t, "gapWidth").and_then(|g| attr_f(g, "val")).unwrap_or(150.0) / 100.0;
                let overlap = el(*t, "overlap").and_then(|g| attr_f(g, "val")).unwrap_or(if stacked { 100.0 } else { 0.0 }) / 100.0;
                let n = ss.len().max(1) as f32;
                let nslots = if stacked { 1.0 } else { n - (n - 1.0) * overlap };
                let bar_w = cat_w / (nslots + gap);
                let mut pos_acc = vec![0.0f64; ncat];
                let mut neg_acc = vec![0.0f64; ncat];
                let show_val_t = el(*t, "dLbls").and_then(|d| el(d, "showVal")).and_then(|v| v.attribute("val")) == Some("1");
                for (si, s) in ss.iter().enumerate() {
                    let col = s.fill.unwrap_or(accent(cc, s.idx));
                    for i in 0..ncat {
                        let Some(mut v) = s.vals.get(i).copied().flatten() else { continue };
                        if pctst {
                            v /= totals[i];
                        }
                        let (v0, v1) = if stacked {
                            let acc = if v >= 0.0 { &mut pos_acc[i] } else { &mut neg_acc[i] };
                            let a = *acc;
                            *acc += v;
                            (a, a + v)
                        } else {
                            (0.0f64.max(lo), v)
                        };
                        let c0 = cat_pos(i) - cat_w / 2.0 + bar_w * gap / 2.0;
                        let off = if stacked { 0.0 } else { si as f32 * bar_w * (1.0 - overlap) };
                        let (a, b) = (vpos(v0), vpos(v1));
                        let rect = if horizontal {
                            // categories bottom-to-top, series stacked from bottom
                            let yy = c0 + off;
                            let yy = cat_pos(i) * 2.0 - yy - bar_w; // mirror within category
                            (a.min(b), yy, (a - b).abs(), bar_w)
                        } else {
                            (c0 + off, a.min(b), bar_w, (a - b).abs())
                        };
                        let pcol = s.pt_fill.iter().find(|p| p.0 == i).map(|p| p.1).unwrap_or(col);
                        if !s.no_fill {
                            fill_rect(pm, rect.0, rect.1, rect.2, rect.3, pcol, ext);
                        }
                        if let (Some(lc), false) = (s.line, s.no_line) {
                            stroke_rect(pm, rect.0, rect.1, rect.2, rect.3, lc, s.line_w.unwrap_or(9525.0), ext);
                        }
                        if show_val_t || has_dlbl(*t, s, "showVal") {
                            let txt = trim_num(s.vals[i].unwrap_or(0.0), if s.vals[i].unwrap_or(0.0).fract() == 0.0 { 1.0 } else { 0.1 });
                            let (lx, ly) = if horizontal { (rect.0 + rect.2 + label_size * 0.3 * EMU_PER_PT, rect.1 + rect.3 / 2.0) } else { (rect.0 + rect.2 / 2.0, rect.1 - label_size * 0.7 * EMU_PER_PT) };
                            r.text.simple_text(&txt, label_size, false, text_col, &font, lx / EMU_PER_PT, ly / EMU_PER_PT, if horizontal { 0.0 } else { 0.5 }, 0.0, ext, Some(pm));
                        }
                    }
                }
            }
            "lineChart" | "line3DChart" | "areaChart" | "area3DChart" | "scatterChart" | "radarChart" => {
                let area = kind.starts_with("area");
                let mut acc = vec![0.0f64; ncat];
                let mut prev_acc = vec![0.0f64; ncat];
                for s in ss {
                    let col = if area { s.fill.unwrap_or(accent(cc, s.idx)) } else { s.line.unwrap_or(accent(cc, s.idx)) };
                    let mut pts = Vec::new();
                    prev_acc.copy_from_slice(&acc);
                    for i in 0..ncat {
                        let Some(mut v) = s.vals.get(i).copied().flatten() else { continue };
                        if pctst {
                            v /= totals[i];
                        }
                        if stacked {
                            acc[i] += v;
                            v = acc[i];
                        }
                        let xp = if scatter && !s.xvals.is_empty() {
                            let (xmin, xmax) = s.xvals.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
                            let f = if xmax > xmin { ((s.xvals.get(i).copied().unwrap_or(0.0) - xmin) / (xmax - xmin)) as f32 } else { 0.5 };
                            pl + f * pw
                        } else {
                            cat_pos(i)
                        };
                        pts.push((i, xp, vpos(v)));
                    }
                    if pts.is_empty() {
                        continue;
                    }
                    if area {
                        let mut pb2 = PathBuilder::new();
                        pb2.move_to(pts[0].1, pts[0].2);
                        for p in &pts[1..] {
                            pb2.line_to(p.1, p.2);
                        }
                        for p in pts.iter().rev() {
                            let base = if stacked { vpos(prev_acc[p.0]) } else { vpos(0.0f64.max(lo)) };
                            pb2.line_to(p.1, base);
                        }
                        pb2.close();
                        if let Some(path) = pb2.finish() {
                            let mut paint = Paint { anti_alias: true, ..Default::default() };
                            paint.set_color(col.to_skia());
                            pm.fill_path(&path, &paint, FillRule::Winding, ext, None);
                        }
                    } else {
                        if !s.no_line && pts.len() > 1 {
                            let mut pb2 = PathBuilder::new();
                            pb2.move_to(pts[0].1, pts[0].2);
                            for p in &pts[1..] {
                                pb2.line_to(p.1, p.2);
                            }
                            if let Some(path) = pb2.finish() {
                                let mut paint = Paint { anti_alias: true, ..Default::default() };
                                paint.set_color(col.to_skia());
                                let st = Stroke { width: s.line_w.unwrap_or(28575.0), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                                pm.stroke_path(&path, &paint, &st, ext, None);
                            }
                        }
                        if s.marker || scatter {
                            let mr = 5.0 * EMU_PER_PT / 2.0;
                            let mcol = s.fill.unwrap_or(col);
                            for p in &pts {
                                if let Some(rc) = Rect::from_xywh(p.1 - mr, p.2 - mr, mr * 2.0, mr * 2.0) {
                                    let mut pb3 = PathBuilder::new();
                                    pb3.push_oval(rc);
                                    if let Some(path) = pb3.finish() {
                                        let mut paint = Paint { anti_alias: true, ..Default::default() };
                                        paint.set_color(mcol.to_skia());
                                        pm.fill_path(&path, &paint, FillRule::Winding, ext, None);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // category axis line
    if !cat_deleted {
        let z = vpos(0.0f64.max(lo).min(hi));
        if horizontal { line(pm, z, pt, z, pb, grid_col, 9525.0, ext) } else { line(pm, pl, z, pr, z, grid_col, 9525.0, ext) }
    }
}

fn has_dlbl(t: Node, s: &Series, what: &str) -> bool {
    let _ = s;
    let on = |n: Option<Node>| n.and_then(|d| el(d, what)).and_then(|v| v.attribute("val")).map(|v| v == "1" || v == "true");
    let ser_node = t.children().filter(|c| c.tag_name().name() == "ser").nth(0);
    on(ser_node.and_then(|n| el(n, "dLbls"))).or(on(el(t, "dLbls"))).unwrap_or(false)
}

#[allow(clippy::too_many_arguments)]
fn draw_legend_entry(r: &mut Renderer, pm: &mut Pixmap, ext: Transform, x: f32, yc: f32, e: &(String, Rgba, bool), sw: f32, gap: f32, size: f32, tc: Rgba, font: &str) {
    if e.2 {
        line(pm, x, yc, x + sw * 1.6, yc, e.1, 28575.0, ext);
        r.text.simple_text(&e.0, size, false, tc, font, (x + sw * 1.6 + gap * 0.5) / EMU_PER_PT, yc / EMU_PER_PT, 0.0, 0.0, ext, Some(pm));
    } else {
        fill_rect(pm, x, yc - sw / 2.0, sw, sw, e.1, ext);
        r.text.simple_text(&e.0, size, false, tc, font, (x + sw + gap * 0.5) / EMU_PER_PT, yc / EMU_PER_PT, 0.0, 0.0, ext, Some(pm));
    }
}

fn wedge(cx: f32, cy: f32, r: f32, r_in: f32, a0: f32, sweep: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let n = ((sweep.abs() / 5.0).ceil() as usize).max(2);
    let pt = |a: f32, rr: f32| (cx + rr * a.to_radians().cos(), cy + rr * a.to_radians().sin());
    if r_in > 0.0 {
        let p = pt(a0, r_in);
        pb.move_to(p.0, p.1);
    } else {
        pb.move_to(cx, cy);
    }
    for i in 0..=n {
        let p = pt(a0 + sweep * i as f32 / n as f32, r);
        pb.line_to(p.0, p.1);
    }
    if r_in > 0.0 {
        for i in (0..=n).rev() {
            let p = pt(a0 + sweep * i as f32 / n as f32, r_in);
            pb.line_to(p.0, p.1);
        }
    }
    pb.close();
    pb.finish()
}

fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Rgba, xf: Transform) {
    if let Some(r) = Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)) {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(c.to_skia());
        pm.fill_rect(r, &paint, xf, None);
    }
}

fn stroke_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Rgba, lw: f32, xf: Transform) {
    if let Some(r) = Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)) {
        let path = PathBuilder::from_rect(r);
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(c.to_skia());
        pm.stroke_path(&path, &paint, &Stroke { width: lw, ..Default::default() }, xf, None);
    }
}

#[allow(clippy::too_many_arguments)]
fn line(pm: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgba, w: f32, xf: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(p) = pb.finish() {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(c.to_skia());
        pm.stroke_path(&p, &paint, &Stroke { width: w, ..Default::default() }, xf, None);
    }
}
