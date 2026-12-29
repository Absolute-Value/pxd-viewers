//! xlsx (SpreadsheetML) reader: workbook, shared strings, styles, theme, sheets.

use crate::xml::{decode_ooxml_escapes, Ev, Reader, Tag};
use egui::Color32;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek};
use std::sync::Arc;

// ---------------------------------------------------------------- colors

#[derive(Clone, Debug, Default)]
pub enum ColorSpec {
    #[default]
    Auto,
    Rgb(u8, u8, u8),
    Theme(u32, f64),
    Indexed(u32, f64),
}

fn parse_color(t: &Tag) -> ColorSpec {
    let tint = t.attr_f64("tint").unwrap_or(0.0);
    if let Some(rgb) = t.attr("rgb") {
        let h = rgb.trim();
        let h = if h.len() == 8 { &h[2..] } else { h };
        if h.len() == 6 {
            if let Ok(v) = u32::from_str_radix(h, 16) {
                let c = ColorSpec::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
                return if tint != 0.0 { apply_spec_tint(c, tint) } else { c };
            }
        }
    }
    if let Some(th) = t.attr_u32("theme") {
        return ColorSpec::Theme(th, tint);
    }
    if let Some(i) = t.attr_u32("indexed") {
        return ColorSpec::Indexed(i, tint);
    }
    ColorSpec::Auto
}

fn apply_spec_tint(c: ColorSpec, tint: f64) -> ColorSpec {
    if let ColorSpec::Rgb(r, g, b) = c {
        let (r, g, b) = apply_tint((r, g, b), tint);
        ColorSpec::Rgb(r, g, b)
    } else {
        c
    }
}

const DEFAULT_INDEXED: [u32; 66] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x000000,
    0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000, 0x008000,
    0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366, 0xFFFFCC,
    0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF,
    0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF,
    0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600,
    0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399,
    0x333333, 0x000000, 0xFFFFFF,
];

pub fn rgb_to_hls(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, l, 0.0);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, l, s)
}

pub fn hls_to_rgb(h: f64, l: f64, s: f64) -> (u8, u8, u8) {
    let f = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    if s == 0.0 {
        return (f(l), f(l), f(l));
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |mut t: f64| {
        if t < 0.0 {
            t += 1.0
        }
        if t > 1.0 {
            t -= 1.0
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (f(hue(h + 1.0 / 3.0)), f(hue(h)), f(hue(h - 1.0 / 3.0)))
}

pub fn apply_tint(c: (u8, u8, u8), tint: f64) -> (u8, u8, u8) {
    if tint == 0.0 {
        return c;
    }
    let (h, mut l, s) = rgb_to_hls(c.0, c.1, c.2);
    if tint < 0.0 {
        l *= 1.0 + tint;
    } else {
        l = l * (1.0 - tint) + tint;
    }
    hls_to_rgb(h, l, s)
}

// ---------------------------------------------------------------- styles

#[derive(Clone, Debug)]
pub struct Font {
    pub name: String,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: u8, // 0 none, 1 single, 2 double
    pub strike: bool,
    pub color: ColorSpec,
    pub vert_align: u8, // 0 baseline 1 super 2 sub
}

impl Default for Font {
    fn default() -> Self {
        Font {
            name: "Calibri".into(),
            size: 11.0,
            bold: false,
            italic: false,
            underline: 0,
            strike: false,
            color: ColorSpec::Auto,
            vert_align: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub enum Fill {
    #[default]
    None,
    Pattern { kind: String, fg: ColorSpec, bg: ColorSpec },
    Gradient(Vec<ColorSpec>),
}

#[derive(Clone, Debug, Default)]
pub struct BorderSide {
    pub style: String, // empty = none
    pub color: ColorSpec,
}

#[derive(Clone, Debug, Default)]
pub struct Border {
    pub left: BorderSide,
    pub right: BorderSide,
    pub top: BorderSide,
    pub bottom: BorderSide,
    pub diagonal: BorderSide,
    pub diag_up: bool,
    pub diag_down: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Alignment {
    pub horizontal: String,
    pub vertical: String,
    pub wrap: bool,
    pub shrink: bool,
    pub indent: u32,
    pub rotation: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Xf {
    pub num_fmt: u32,
    pub font: usize,
    pub fill: usize,
    pub border: usize,
    pub align: Alignment,
}

#[derive(Default)]
pub struct Styles {
    pub num_fmts: HashMap<u32, String>,
    pub fonts: Vec<Font>,
    pub fills: Vec<Fill>,
    pub borders: Vec<Border>,
    pub xfs: Vec<Xf>,
    pub indexed: Vec<u32>,
}

#[derive(Default)]
pub struct Theme {
    pub colors: Vec<(u8, u8, u8)>, // dk1 lt1 dk2 lt2 accent1..6 hlink folHlink
    pub minor_font: String,
    pub major_font: String,
    pub minor_font_jpan: String,
    pub major_font_jpan: String,
}

// ---------------------------------------------------------------- cells

#[derive(Clone, Debug)]
pub struct Run {
    pub text: String,
    pub font: Option<Font>,
}

#[derive(Clone, Debug)]
pub enum Value {
    Empty,
    Number(f64),
    Str(String),
    Rich(std::sync::Arc<Vec<Run>>),
    Bool(bool),
    Error(String),
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub col: u32,
    pub value: Value,
    pub style: u32,
    pub formula: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RowInfo {
    pub height: Option<f32>, // points
    pub hidden: bool,
    pub style: Option<u32>,
    pub cells: Vec<Cell>, // sorted by col
}

#[derive(Clone, Debug)]
pub struct ColInfo {
    pub min: u32,
    pub max: u32,
    pub width: Option<f64>,
    pub hidden: bool,
    pub style: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

#[derive(Default)]
pub struct Sheet {
    pub rows: BTreeMap<u32, RowInfo>,
    pub cols: Vec<ColInfo>,
    pub default_row_height: Option<f32>,
    pub default_col_width: Option<f64>,
    pub base_col_width: Option<f64>,
    pub merges: Vec<Range>,
    pub show_grid: bool,
    pub zoom: f32,
    pub freeze_rows: u32,
    pub freeze_cols: u32,
    pub max_row: u32,
    pub max_col: u32,
    pub tab_color: Option<ColorSpec>,
    /// pictures / shapes that are not rendered
    pub has_drawings: bool,
    pub drawing_rid: Option<String>,
    pub charts: Vec<crate::chart::ChartObj>,
    pub pictures: Vec<Picture>,
    pub shapes: Vec<crate::shape::ShapeObj>,
}

pub struct Picture {
    pub z: usize,
    /// unique key for texture caching
    pub key: String,
    pub anchor: crate::chart::Anchor,
    pub pic: crate::chart::PicRef,
    /// None when the format cannot be decoded (EMF/WMF/TIFF...)
    pub image: Option<Arc<egui::ColorImage>>,
    pub format: String,
}

impl Sheet {
    pub fn cell(&self, r: u32, c: u32) -> Option<&Cell> {
        let row = self.rows.get(&r)?;
        row.cells
            .binary_search_by_key(&c, |x| x.col)
            .ok()
            .map(|i| &row.cells[i])
    }
    pub fn col_info(&self, c: u32) -> Option<&ColInfo> {
        self.cols.iter().find(|ci| ci.min <= c && c <= ci.max)
    }
    /// Effective style index: cell > row (customFormat) > column > 0.
    pub fn style_at(&self, r: u32, c: u32) -> u32 {
        if let Some(row) = self.rows.get(&r) {
            if let Ok(i) = row.cells.binary_search_by_key(&c, |x| x.col) {
                return row.cells[i].style;
            }
            if let Some(s) = row.style {
                return s;
            }
        }
        self.col_info(c).and_then(|ci| ci.style).unwrap_or(0)
    }
}

pub struct SheetMeta {
    pub name: String,
    pub path: String,
    pub hidden: bool,
}

pub struct Workbook {
    pub sheets: Vec<SheetMeta>,
    pub styles: Styles,
    pub theme: Theme,
    pub date1904: bool,
    pub loaded: Vec<Option<Sheet>>,
    pub active_tab: usize,
    zip: zip::ZipArchive<std::io::Cursor<Vec<u8>>>,
    shared: Vec<Value>,
    charts_done: Vec<bool>,
    images: HashMap<String, Option<Arc<egui::ColorImage>>>,
}

// ---------------------------------------------------------------- helpers

fn read_part<R: Read + Seek>(z: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let name = name.trim_start_matches('/');
    let real = if z.index_for_name(name).is_some() {
        name.to_string()
    } else {
        z.file_names()
            .filter_map(|n| n.ok())
            .find(|n| n.eq_ignore_ascii_case(name))
            .map(|s| s.to_string())?
    };
    let mut f = z.by_name(&real).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn read_bytes<R: Read + Seek>(z: &mut zip::ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    let name = name.trim_start_matches('/');
    let mut f = z.by_name(name).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// Decode PNG/JPEG/GIF/BMP (and EMF/WMF/TIFF on Windows) into an RGBA image (large images are reduced to 4096px).
fn decode_image(bytes: &[u8]) -> Option<Arc<egui::ColorImage>> {
    if crate::metafile::is_platform_format(bytes) {
        return crate::metafile::decode(bytes).map(Arc::new);
    }
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > 4096 || img.height() > 4096 { img.thumbnail(4096, 4096) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(Arc::new(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())))
}

fn resolve_path(base_dir: &str, target: &str) -> String {
    if let Some(t) = target.strip_prefix('/') {
        return t.to_string();
    }
    let mut parts: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn rels_for(part: &str) -> String {
    let (dir, file) = match part.rfind('/') {
        Some(i) => (&part[..i], &part[i + 1..]),
        None => ("", part),
    };
    if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    }
}

fn dir_of(part: &str) -> &str {
    part.rfind('/').map(|i| &part[..i]).unwrap_or("")
}

/// Map relationship id -> (type, resolved target)
fn read_rels<R: Read + Seek>(
    z: &mut zip::ZipArchive<R>,
    part: &str,
) -> HashMap<String, (String, String)> {
    let mut m = HashMap::new();
    if let Some(x) = read_part(z, &rels_for(part)) {
        for ev in Reader::new(&x) {
            if let Ev::Start(t) = ev {
                if t.name == "Relationship" {
                    if let (Some(id), Some(target)) = (t.attr("Id"), t.attr("Target")) {
                        let ty = t.attr("Type").unwrap_or_default().to_string();
                        let external = t.attr("TargetMode").as_deref() == Some("External");
                        let resolved = if external {
                            target.to_string()
                        } else {
                            resolve_path(dir_of(part), &target)
                        };
                        m.insert(id.to_string(), (ty, resolved));
                    }
                }
            }
        }
    }
    m
}

pub fn col_index(letters: &str) -> u32 {
    let mut c = 0u32;
    for ch in letters.chars() {
        if ch.is_ascii_alphabetic() {
            c = c * 26 + (ch.to_ascii_uppercase() as u32 - 'A' as u32 + 1);
        }
    }
    c.saturating_sub(1)
}

pub fn col_name(mut c: u32) -> String {
    let mut s = Vec::new();
    c += 1;
    while c > 0 {
        let m = (c - 1) % 26;
        s.push((b'A' + m as u8) as char);
        c = (c - 1) / 26;
    }
    s.iter().rev().collect()
}

/// "B12" -> (row 11, col 1)
pub fn parse_ref(s: &str) -> Option<(u32, u32)> {
    let s = s.replace('$', "");
    let split = s.find(|c: char| c.is_ascii_digit())?;
    let col = col_index(&s[..split]);
    let row: u32 = s[split..].parse().ok()?;
    Some((row.checked_sub(1)?, col))
}

fn parse_range(s: &str) -> Option<Range> {
    let mut it = s.split(':');
    let a = parse_ref(it.next()?)?;
    let b = it.next().and_then(parse_ref).unwrap_or(a);
    Some(Range { r0: a.0.min(b.0), c0: a.1.min(b.1), r1: a.0.max(b.0), c1: a.1.max(b.1) })
}

// ---------------------------------------------------------------- parsing

fn parse_font_props(t: &Tag, f: &mut Font) {
    match t.name {
        "b" => f.bold = t.attr_bool("val").unwrap_or(true),
        "i" => f.italic = t.attr_bool("val").unwrap_or(true),
        "strike" => f.strike = t.attr_bool("val").unwrap_or(true),
        "u" => {
            f.underline = match t.attr("val").as_deref() {
                None | Some("single") | Some("singleAccounting") => 1,
                Some("double") | Some("doubleAccounting") => 2,
                _ => 0,
            }
        }
        "sz" => f.size = t.attr_f64("val").unwrap_or(11.0) as f32,
        "color" => f.color = parse_color(t),
        "name" | "rFont" => f.name = t.attr("val").unwrap_or_default().to_string(),
        "vertAlign" => {
            f.vert_align = match t.attr("val").as_deref() {
                Some("superscript") => 1,
                Some("subscript") => 2,
                _ => 0,
            }
        }
        _ => {}
    }
}

fn parse_styles(x: &str) -> Styles {
    let mut st = Styles::default();
    #[derive(PartialEq)]
    enum Sec {
        None,
        Fonts,
        Fills,
        Borders,
        CellXfs,
        Colors,
    }
    let mut sec = Sec::None;
    let mut font = Font::default();
    let mut fill = Fill::None;
    let mut border = Border::default();
    let mut side: Option<&'static str> = None;
    let mut xf: Option<Xf> = None;
    let mut grad: Vec<ColorSpec> = Vec::new();
    let mut in_pattern = false;
    let mut in_gradient = false;
    let mut indexed: Vec<u32> = Vec::new();

    for ev in Reader::new(x) {
        match ev {
            Ev::Start(t) => match t.name {
                "numFmt" => {
                    if let (Some(id), Some(code)) = (t.attr_u32("numFmtId"), t.attr("formatCode")) {
                        st.num_fmts.insert(id, code.to_string());
                    }
                }
                "fonts" => sec = Sec::Fonts,
                "fills" => sec = Sec::Fills,
                "borders" => sec = Sec::Borders,
                "cellXfs" => sec = Sec::CellXfs,
                "colors" => sec = Sec::Colors,
                "cellStyleXfs" | "dxfs" | "cellStyles" | "tableStyles" => sec = Sec::None,
                "rgbColor" if sec == Sec::Colors => {
                    if let Some(v) = t.attr("rgb") {
                        let h = if v.len() == 8 { &v[2..] } else { &v[..] };
                        indexed.push(u32::from_str_radix(h, 16).unwrap_or(0));
                    }
                }
                "font" if sec == Sec::Fonts => font = Font::default(),
                _ if sec == Sec::Fonts => parse_font_props(&t, &mut font),
                "fill" if sec == Sec::Fills => fill = Fill::None,
                "patternFill" if sec == Sec::Fills => {
                    in_pattern = true;
                    let kind = t.attr("patternType").map(|s| s.to_string());
                    fill = Fill::Pattern {
                        kind: kind.unwrap_or_else(|| "solid".into()),
                        fg: ColorSpec::Auto,
                        bg: ColorSpec::Auto,
                    };
                    if t.attr("patternType").is_none() {
                        // no pattern type: Excel treats as none unless colors given
                        fill = Fill::Pattern { kind: "implicit".into(), fg: ColorSpec::Auto, bg: ColorSpec::Auto };
                    }
                }
                "fgColor" if in_pattern => {
                    if let Fill::Pattern { fg, .. } = &mut fill {
                        *fg = parse_color(&t);
                    }
                }
                "bgColor" if in_pattern => {
                    if let Fill::Pattern { bg, .. } = &mut fill {
                        *bg = parse_color(&t);
                    }
                }
                "gradientFill" if sec == Sec::Fills => {
                    in_gradient = true;
                    grad.clear();
                }
                "color" if in_gradient => grad.push(parse_color(&t)),
                "border" if sec == Sec::Borders => {
                    border = Border {
                        diag_up: t.attr_bool("diagonalUp").unwrap_or(false),
                        diag_down: t.attr_bool("diagonalDown").unwrap_or(false),
                        ..Default::default()
                    };
                }
                "left" | "right" | "top" | "bottom" | "diagonal" | "start" | "end"
                    if sec == Sec::Borders =>
                {
                    let name: &'static str = match t.name {
                        "left" | "start" => "left",
                        "right" | "end" => "right",
                        "top" => "top",
                        "bottom" => "bottom",
                        _ => "diagonal",
                    };
                    side = Some(name);
                    let s = BorderSide {
                        style: t.attr("style").unwrap_or_default().to_string(),
                        color: ColorSpec::Auto,
                    };
                    match name {
                        "left" => border.left = s,
                        "right" => border.right = s,
                        "top" => border.top = s,
                        "bottom" => border.bottom = s,
                        _ => border.diagonal = s,
                    }
                }
                "color" if sec == Sec::Borders => {
                    let c = parse_color(&t);
                    match side {
                        Some("left") => border.left.color = c,
                        Some("right") => border.right.color = c,
                        Some("top") => border.top.color = c,
                        Some("bottom") => border.bottom.color = c,
                        Some(_) => border.diagonal.color = c,
                        None => {}
                    }
                }
                "xf" if sec == Sec::CellXfs => {
                    xf = Some(Xf {
                        num_fmt: t.attr_u32("numFmtId").unwrap_or(0),
                        font: t.attr_u32("fontId").unwrap_or(0) as usize,
                        fill: t.attr_u32("fillId").unwrap_or(0) as usize,
                        border: t.attr_u32("borderId").unwrap_or(0) as usize,
                        align: Alignment::default(),
                    });
                    if t.self_closing {
                        // End event follows and pushes
                    }
                }
                "alignment" if sec == Sec::CellXfs => {
                    if let Some(xf) = xf.as_mut() {
                        xf.align = Alignment {
                            horizontal: t.attr("horizontal").unwrap_or_default().to_string(),
                            vertical: t.attr("vertical").unwrap_or_default().to_string(),
                            wrap: t.attr_bool("wrapText").unwrap_or(false),
                            shrink: t.attr_bool("shrinkToFit").unwrap_or(false),
                            indent: t.attr_u32("indent").unwrap_or(0),
                            rotation: t.attr_f64("textRotation").unwrap_or(0.0) as i32,
                        };
                    }
                }
                _ => {}
            },
            Ev::End(n) => match n {
                "font" if sec == Sec::Fonts => st.fonts.push(std::mem::take(&mut font)),
                "fill" if sec == Sec::Fills => {
                    if let Fill::Pattern { kind, fg, bg } = &fill {
                        if kind == "implicit" {
                            fill = if matches!(fg, ColorSpec::Auto) && matches!(bg, ColorSpec::Auto) {
                                Fill::None
                            } else {
                                Fill::Pattern { kind: "solid".into(), fg: fg.clone(), bg: bg.clone() }
                            };
                        }
                    }
                    st.fills.push(std::mem::take(&mut fill))
                }
                "patternFill" => in_pattern = false,
                "gradientFill" => {
                    in_gradient = false;
                    fill = Fill::Gradient(std::mem::take(&mut grad));
                }
                "border" if sec == Sec::Borders => st.borders.push(std::mem::take(&mut border)),
                "left" | "right" | "top" | "bottom" | "diagonal" | "start" | "end" => side = None,
                "xf" if sec == Sec::CellXfs => {
                    if let Some(x) = xf.take() {
                        st.xfs.push(x);
                    }
                }
                "fonts" | "fills" | "borders" | "cellXfs" | "colors" => sec = Sec::None,
                _ => {}
            },
            _ => {}
        }
    }
    if st.fonts.is_empty() {
        st.fonts.push(Font::default());
    }
    if st.xfs.is_empty() {
        st.xfs.push(Xf::default());
    }
    st.indexed = if indexed.is_empty() { DEFAULT_INDEXED.to_vec() } else { indexed };
    st
}

fn parse_theme(x: &str) -> Theme {
    let mut th = Theme::default();
    let mut in_scheme = false;
    let mut slot: Option<usize> = None;
    let order = [
        "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5",
        "accent6", "hlink", "folHlink",
    ];
    let mut cols = vec![(0u8, 0u8, 0u8); 12];
    let mut font_ctx: Option<bool> = None; // Some(true)=major
    for ev in Reader::new(x) {
        match ev {
            Ev::Start(t) => match t.name {
                "clrScheme" => in_scheme = true,
                n if in_scheme && order.contains(&n) => {
                    slot = order.iter().position(|o| *o == n)
                }
                "srgbClr" | "sysClr" if slot.is_some() => {
                    let v = t.attr("lastClr").or_else(|| t.attr("val")).unwrap_or_default();
                    if let Ok(v) = u32::from_str_radix(v.trim(), 16) {
                        cols[slot.unwrap()] = ((v >> 16) as u8, (v >> 8) as u8, v as u8);
                    }
                    if t.attr("lastClr").is_none() && t.name == "sysClr" {
                        cols[slot.unwrap()] = match t.attr("val").as_deref() {
                            Some("window") => (255, 255, 255),
                            _ => (0, 0, 0),
                        };
                    }
                }
                "majorFont" => font_ctx = Some(true),
                "minorFont" => font_ctx = Some(false),
                "latin" if font_ctx.is_some() => {
                    let tf = t.attr("typeface").unwrap_or_default().to_string();
                    if font_ctx == Some(true) {
                        th.major_font = tf
                    } else {
                        th.minor_font = tf
                    }
                }
                "font" if font_ctx.is_some() && t.attr("script").as_deref() == Some("Jpan") => {
                    let tf = t.attr("typeface").unwrap_or_default().to_string();
                    if font_ctx == Some(true) {
                        th.major_font_jpan = tf
                    } else {
                        th.minor_font_jpan = tf
                    }
                }
                _ => {}
            },
            Ev::End(n) => match n {
                "clrScheme" => in_scheme = false,
                "majorFont" | "minorFont" => font_ctx = None,
                n if order.contains(&n) => slot = None,
                _ => {}
            },
            _ => {}
        }
    }
    th.colors = cols;
    th
}

/// Parse the content of <si> / <is>: plain text or rich runs. Phonetic runs (<rPh>) are skipped.
struct RichParser {
    runs: Vec<Run>,
    cur_font: Option<Font>,
    text: String,
    in_t: bool,
    in_rph: bool,
    in_rpr: bool,
    in_run: bool,
    has_runs: bool,
}

impl RichParser {
    fn new() -> Self {
        RichParser {
            runs: vec![],
            cur_font: None,
            text: String::new(),
            in_t: false,
            in_rph: false,
            in_rpr: false,
            in_run: false,
            has_runs: false,
        }
    }
    fn start(&mut self, t: &Tag) {
        match t.name {
            "rPh" => self.in_rph = true,
            "r" if !self.in_rph => {
                self.in_run = true;
                self.has_runs = true;
                self.cur_font = None;
                self.text.clear();
            }
            "rPr" if self.in_run => {
                self.in_rpr = true;
                self.cur_font = Some(Font::default());
            }
            "t" if !self.in_rph => self.in_t = true,
            _ if self.in_rpr => {
                if let Some(f) = self.cur_font.as_mut() {
                    parse_font_props(t, f)
                }
            }
            _ => {}
        }
    }
    fn end(&mut self, n: &str) {
        match n {
            "rPh" => self.in_rph = false,
            "rPr" => self.in_rpr = false,
            "t" => self.in_t = false,
            "r" if self.in_run => {
                self.in_run = false;
                self.runs.push(Run {
                    text: decode_ooxml_escapes(&self.text),
                    font: self.cur_font.take(),
                });
                self.text.clear();
            }
            _ => {}
        }
    }
    fn text(&mut self, s: &str) {
        if self.in_t && !self.in_rph {
            self.text.push_str(s);
        }
    }
    fn finish(self) -> Value {
        if self.has_runs {
            if self.runs.iter().all(|r| r.font.is_none()) {
                Value::Str(self.runs.iter().map(|r| r.text.as_str()).collect())
            } else {
                Value::Rich(std::sync::Arc::new(self.runs))
            }
        } else {
            Value::Str(decode_ooxml_escapes(&self.text))
        }
    }
}

fn parse_shared(x: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut p: Option<RichParser> = None;
    for ev in Reader::new(x) {
        match ev {
            Ev::Start(t) => {
                if t.name == "si" {
                    p = Some(RichParser::new());
                } else if let Some(p) = p.as_mut() {
                    p.start(&t)
                }
            }
            Ev::End(n) => {
                if n == "si" {
                    if let Some(p) = p.take() {
                        out.push(p.finish());
                    }
                } else if let Some(p) = p.as_mut() {
                    p.end(n)
                }
            }
            Ev::Text(s) => {
                if let Some(p) = p.as_mut() {
                    p.text(&s)
                }
            }
        }
    }
    out
}

fn parse_sheet(x: &str, shared: &[Value]) -> Sheet {
    let mut sh = Sheet { show_grid: true, zoom: 1.0, ..Default::default() };
    let mut cur_row: Option<(u32, RowInfo)> = None;
    let mut next_row = 0u32;
    let mut next_col = 0u32;
    // current cell
    let mut c_ref: (u32, u32) = (0, 0);
    let mut c_type = String::new();
    let mut c_style = 0u32;
    let mut c_v: Option<String> = None;
    let mut c_f: Option<String> = None;
    let mut in_v = false;
    let mut in_f = false;
    let mut inline: Option<RichParser> = None;
    let mut in_cell = false;
    let mut in_sheetview = false;
    let mut sheetview_done = false;

    let flush_row = |sh: &mut Sheet, cur: Option<(u32, RowInfo)>| {
        if let Some((r, mut info)) = cur {
            info.cells.sort_by_key(|c| c.col);
            if !info.cells.is_empty() {
                sh.max_row = sh.max_row.max(r);
                sh.max_col = sh.max_col.max(info.cells.last().unwrap().col);
            }
            if info.height.is_some() || info.hidden || info.style.is_some() || !info.cells.is_empty() {
                sh.rows.insert(r, info);
            }
        }
    };

    for ev in Reader::new(x) {
        match ev {
            Ev::Start(t) => {
                if let Some(p) = inline.as_mut() {
                    p.start(&t);
                    continue;
                }
                match t.name {
                    "sheetPr" => {}
                    "tabColor" => sh.tab_color = Some(parse_color(&t)),
                    "sheetView" if !sheetview_done => {
                        in_sheetview = true;
                        if t.attr_bool("showGridLines") == Some(false) {
                            sh.show_grid = false;
                        }
                        if let Some(z) = t.attr_f64("zoomScale") {
                            if z > 0.0 {
                                sh.zoom = (z / 100.0) as f32;
                            }
                        }
                    }
                    "pane" if in_sheetview => {
                        let frozen = matches!(t.attr("state").as_deref(), Some("frozen") | Some("frozenSplit"));
                        if frozen {
                            sh.freeze_cols = t.attr_f64("xSplit").unwrap_or(0.0) as u32;
                            sh.freeze_rows = t.attr_f64("ySplit").unwrap_or(0.0) as u32;
                        }
                    }
                    "sheetFormatPr" => {
                        sh.default_row_height = t.attr_f64("defaultRowHeight").map(|v| v as f32);
                        sh.default_col_width = t.attr_f64("defaultColWidth");
                        sh.base_col_width = t.attr_f64("baseColWidth");
                    }
                    "col" => {
                        let min = t.attr_u32("min").unwrap_or(1).max(1) - 1;
                        let max = t.attr_u32("max").unwrap_or(min + 1).max(1) - 1;
                        sh.cols.push(ColInfo {
                            min,
                            max: max.min(16383),
                            width: t.attr_f64("width"),
                            hidden: t.attr_bool("hidden").unwrap_or(false),
                            style: t.attr_u32("style").filter(|s| *s != 0),
                        });
                    }
                    "row" => {
                        let prev = cur_row.take();
                        flush_row(&mut sh, prev);
                        let r = t.attr_u32("r").map(|r| r.max(1) - 1).unwrap_or(next_row);
                        next_row = r + 1;
                        next_col = 0;
                        let custom_fmt = t.attr_bool("customFormat").unwrap_or(false);
                        cur_row = Some((
                            r,
                            RowInfo {
                                height: t.attr_f64("ht").map(|v| v as f32),
                                hidden: t.attr_bool("hidden").unwrap_or(false),
                                style: if custom_fmt { t.attr_u32("s") } else { None },
                                cells: Vec::new(),
                            },
                        ));
                    }
                    "c" => {
                        in_cell = true;
                        let row_idx = cur_row.as_ref().map(|r| r.0).unwrap_or(0);
                        c_ref = t
                            .attr("r")
                            .and_then(|s| parse_ref(&s))
                            .unwrap_or((row_idx, next_col));
                        next_col = c_ref.1 + 1;
                        c_type = t.attr("t").unwrap_or_default().to_string();
                        c_style = t.attr_u32("s").unwrap_or(0);
                        c_v = None;
                        c_f = None;
                    }
                    "v" if in_cell => {
                        in_v = true;
                        c_v.get_or_insert_with(String::new);
                    }
                    "f" if in_cell => {
                        in_f = true;
                        c_f.get_or_insert_with(String::new);
                    }
                    "is" if in_cell => inline = Some(RichParser::new()),
                    "mergeCell" => {
                        if let Some(r) = t.attr("ref").and_then(|s| parse_range(&s)) {
                            if r.r0 != r.r1 || r.c0 != r.c1 {
                                sh.merges.push(r);
                            }
                        }
                    }
                    "drawing" => sh.drawing_rid = t.attr("id").map(|s| s.to_string()),
                    _ => {}
                }
            }
            Ev::End(n) => {
                if let Some(p) = inline.as_mut() {
                    if n == "is" {
                        let v = inline.take().unwrap().finish();
                        c_v = None;
                        c_type = "inline".into();
                        // stash value via c_f? store separately
                        if let Some((_, row)) = cur_row.as_mut() {
                            row.cells.push(Cell { col: c_ref.1, value: v, style: c_style, formula: None });
                        }
                        in_cell = false; // cell pushed; ignore the rest
                    } else {
                        p.end(n);
                    }
                    continue;
                }
                match n {
                    "v" => in_v = false,
                    "f" => in_f = false,
                    "sheetView" => {
                        in_sheetview = false;
                        sheetview_done = true;
                    }
                    "c" if in_cell => {
                        in_cell = false;
                        let raw = c_v.take();
                        let value = match (c_type.as_str(), raw) {
                            (_, None) => Value::Empty,
                            ("s", Some(v)) => v
                                .trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|i| shared.get(i).cloned())
                                .unwrap_or(Value::Empty),
                            ("str", Some(v)) | ("inlineStr", Some(v)) => Value::Str(decode_ooxml_escapes(&v)),
                            ("b", Some(v)) => Value::Bool(v.trim() == "1" || v.trim() == "true"),
                            ("e", Some(v)) => Value::Error(v),
                            ("d", Some(v)) => Value::Str(v),
                            (_, Some(v)) => match v.trim().parse::<f64>() {
                                Ok(f) => Value::Number(f),
                                Err(_) => Value::Str(v),
                            },
                        };
                        let formula = c_f.take().filter(|f| !f.is_empty());
                        if let Some((_, row)) = cur_row.as_mut() {
                            row.cells.push(Cell { col: c_ref.1, value, style: c_style, formula });
                        }
                    }
                    "row" => {
                        let prev = cur_row.take();
                        flush_row(&mut sh, prev);
                    }
                    _ => {}
                }
            }
            Ev::Text(s) => {
                if let Some(p) = inline.as_mut() {
                    p.text(&s);
                } else if in_v {
                    if let Some(v) = c_v.as_mut() {
                        v.push_str(&s)
                    }
                } else if in_f {
                    if let Some(f) = c_f.as_mut() {
                        f.push_str(&s)
                    }
                }
            }
        }
    }
    flush_row(&mut sh, cur_row.take());
    for m in &sh.merges {
        sh.max_row = sh.max_row.max(m.r1);
        sh.max_col = sh.max_col.max(m.c1);
    }
    // rows which only carry height/style may extend the used area for drawing fills
    if let Some((&r, _)) = sh.rows.iter().next_back() {
        sh.max_row = sh.max_row.max(r.min(sh.max_row + 200));
    }
    sh
}

// ---------------------------------------------------------------- workbook

impl Workbook {
    pub fn open(bytes: Vec<u8>) -> Result<Workbook, String> {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| format!("xlsxファイルを開けません (zip): {e}"))?;
        let root = read_rels(&mut z, "");
        let wb_path = root
            .values()
            .find(|(ty, _)| ty.ends_with("/officeDocument"))
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| "xl/workbook.xml".into());
        let wb_xml = read_part(&mut z, &wb_path).ok_or("workbook.xml が見つかりません (xlsx形式ではない可能性があります)")?;
        let rels = read_rels(&mut z, &wb_path);

        let mut sheets = Vec::new();
        let mut date1904 = false;
        let mut active_tab = 0usize;
        for ev in Reader::new(&wb_xml) {
            if let Ev::Start(t) = ev {
                match t.name {
                    "workbookPr" => date1904 = t.attr_bool("date1904").unwrap_or(false),
                    "workbookView" => active_tab = t.attr_u32("activeTab").unwrap_or(0) as usize,
                    "sheet" => {
                        let name = t.attr("name").unwrap_or_default().to_string();
                        let rid = t.attr("id").unwrap_or_default().to_string();
                        let path = rels.get(&rid).map(|(_, p)| p.clone()).unwrap_or_default();
                        let hidden = matches!(t.attr("state").as_deref(), Some("hidden") | Some("veryHidden"));
                        sheets.push(SheetMeta { name, path, hidden });
                    }
                    _ => {}
                }
            }
        }

        let find_rel = |suffix: &str| {
            rels.values().find(|(ty, _)| ty.ends_with(suffix)).map(|(_, p)| p.clone())
        };
        let styles = find_rel("/styles")
            .and_then(|p| read_part(&mut z, &p))
            .map(|x| parse_styles(&x))
            .unwrap_or_else(|| parse_styles(""));
        let theme = find_rel("/theme")
            .and_then(|p| read_part(&mut z, &p))
            .map(|x| parse_theme(&x))
            .unwrap_or_else(|| {
                let mut t = parse_theme("");
                t.colors = vec![
                    (0, 0, 0), (255, 255, 255), (0x44, 0x54, 0x6A), (0xE7, 0xE6, 0xE6),
                    (0x44, 0x72, 0xC4), (0xED, 0x7D, 0x31), (0xA5, 0xA5, 0xA5), (0xFF, 0xC0, 0),
                    (0x5B, 0x9B, 0xD5), (0x70, 0xAD, 0x47), (0x05, 0x63, 0xC1), (0x95, 0x4F, 0x72),
                ];
                t
            });
        let shared = find_rel("/sharedStrings")
            .and_then(|p| read_part(&mut z, &p))
            .map(|x| parse_shared(&x))
            .unwrap_or_default();

        // only real worksheets (chartsheets etc. are skipped)
        let sheets: Vec<SheetMeta> = sheets
            .into_iter()
            .filter(|s| {
                rels.values().any(|(ty, p)| p == &s.path && ty.ends_with("/worksheet"))
            })
            .collect();
        if sheets.is_empty() {
            return Err("ワークシートがありません".into());
        }
        let n = sheets.len();
        let mut active_tab = active_tab.min(n - 1);
        if sheets[active_tab].hidden {
            active_tab = sheets.iter().position(|s| !s.hidden).unwrap_or(0);
        }
        Ok(Workbook {
            sheets,
            styles,
            theme,
            date1904,
            loaded: (0..n).map(|_| None).collect(),
            charts_done: vec![false; n],
            images: HashMap::new(),
            active_tab,
            zip: z,
            shared,
        })
    }

    /// A one-sheet workbook from CSV / TSV, named after the file. Numbers become numbers
    /// (leading zeros stay text), everything else text; the font is Excel's Japanese default.
    pub fn from_csv(bytes: &[u8], file_name: &str) -> Result<Workbook, String> {
        use crate::csv;
        let ext = file_name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        let text = csv::decode(bytes);
        let rows = csv::parse(&text, csv::delimiter(&text, &ext));
        let mut sh = Sheet { show_grid: true, zoom: 1.0, ..Default::default() };
        let mut widths: Vec<f64> = Vec::new();
        // columns of codes such as postal codes stay text (see csv::is_code)
        let mut code_cols: Vec<bool> = Vec::new();
        for fields in &rows {
            for (c, f) in fields.iter().enumerate().take(16_384) {
                if csv::is_code(f) {
                    if code_cols.len() <= c {
                        code_cols.resize(c + 1, false);
                    }
                    code_cols[c] = true;
                }
            }
        }
        for (r, fields) in rows.iter().enumerate().take(1_048_576) {
            let mut cells = Vec::new();
            for (c, f) in fields.iter().enumerate().take(16_384) {
                if f.is_empty() {
                    continue;
                }
                let as_number = if code_cols.get(c).copied().unwrap_or(false) { None } else { csv::number(f) };
                let value = match as_number {
                    Some(n) => Value::Number(n),
                    None => Value::Str(f.clone()),
                };
                if widths.len() <= c {
                    widths.resize(c + 1, 0.0);
                }
                widths[c] = widths[c].max(f.lines().map(csv::text_width).fold(0.0, f64::max));
                cells.push(Cell { col: c as u32, value, style: 0, formula: None });
            }
            if let Some(last) = cells.last() {
                sh.max_row = sh.max_row.max(r as u32);
                sh.max_col = sh.max_col.max(last.col);
                sh.rows.insert(r as u32, RowInfo { cells, ..Default::default() });
            }
        }
        // widths that fit the text, up to 50 characters (Excel itself opens CSV at 8.43)
        for (c, w) in widths.iter().enumerate() {
            let width = Some((w + 1.5).clamp(8.43, 50.0));
            sh.cols.push(ColInfo { min: c as u32, max: c as u32, width, hidden: false, style: None });
        }
        let mut styles = parse_styles("");
        styles.fonts = vec![Font { name: "游ゴシック".into(), size: 11.0, ..Default::default() }];
        let name = file_name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(file_name).to_string();
        // an empty zip archive (only the end-of-central-directory record): CSV has no parts to read
        let mut eocd = vec![0u8; 22];
        eocd[..4].copy_from_slice(b"PK\x05\x06");
        let zip = zip::ZipArchive::new(std::io::Cursor::new(eocd)).map_err(|e| e.to_string())?;
        Ok(Workbook {
            sheets: vec![SheetMeta { name, path: String::new(), hidden: false }],
            styles,
            theme: parse_theme(""),
            date1904: false,
            loaded: vec![Some(sh)],
            charts_done: vec![true],
            images: HashMap::new(),
            active_tab: 0,
            zip,
            shared: Vec::new(),
        })
    }

    fn load_cells(&mut self, i: usize) {
        if self.loaded[i].is_none() {
            let path = self.sheets[i].path.clone();
            let sh = read_part(&mut self.zip, &path)
                .map(|x| parse_sheet(&x, &self.shared))
                .unwrap_or_else(|| Sheet { show_grid: true, zoom: 1.0, ..Default::default() });
            self.loaded[i] = Some(sh);
        }
    }

    pub fn sheet(&mut self, i: usize) -> &Sheet {
        self.load_cells(i);
        if !self.charts_done[i] {
            self.charts_done[i] = true;
            let (charts, pictures, shapes, other) = self.load_drawing(i);
            let sh = self.loaded[i].as_mut().unwrap();
            sh.shapes = shapes;
            sh.charts = charts;
            sh.pictures = pictures;
            sh.has_drawings = other;
        }
        self.loaded[i].as_ref().unwrap()
    }

    #[allow(clippy::type_complexity)]
    fn load_drawing(&mut self, i: usize) -> (Vec<crate::chart::ChartObj>, Vec<Picture>, Vec<crate::shape::ShapeObj>, bool) {
        let empty = (vec![], vec![], vec![], false);
        let Some(rid) = self.loaded[i].as_ref().and_then(|s| s.drawing_rid.clone()) else { return empty };
        let sheet_path = self.sheets[i].path.clone();
        let rels = read_rels(&mut self.zip, &sheet_path);
        let Some((_, dpath)) = rels.get(&rid).cloned() else { return empty };
        let Some(dxml) = read_part(&mut self.zip, &dpath) else { return empty };
        let items = crate::chart::parse_drawing(&dxml, &self.theme.colors);
        let drels = read_rels(&mut self.zip, &dpath);
        let mut charts = Vec::new();
        for (z, anchor, cid) in items.charts {
            let Some((_, cpath)) = drels.get(&cid).cloned() else { continue };
            let Some(cxml) = read_part(&mut self.zip, &cpath) else { continue };
            let Some(mut chart) = crate::chart::parse_chart(&cxml, &self.theme.colors) else { continue };
            self.fill_from_refs(&mut chart, i);
            charts.push(crate::chart::ChartObj { z, anchor, chart });
        }
        let mut pictures = Vec::new();
        for (z, anchor, pic) in items.pics {
            let Some((_, mpath)) = drels.get(&pic.embed).cloned() else { continue };
            let format = mpath.rsplit('.').next().unwrap_or("").to_ascii_uppercase();
            let image = match self.images.get(&mpath) {
                Some(img) => img.clone(),
                None => {
                    let img = read_bytes(&mut self.zip, &mpath).and_then(|b| decode_image(&b));
                    self.images.insert(mpath.clone(), img.clone());
                    img
                }
            };
            pictures.push(Picture { z, key: mpath, anchor, pic, image, format });
        }
        (charts, pictures, items.shapes, items.other)
    }

    /// Charts written without cached values (e.g. by some libraries): read the cells.
    fn fill_from_refs(&mut self, chart: &mut crate::chart::Chart, cur: usize) {
        for g in &mut chart.groups {
            for s in &mut g.series {
                if s.vals.iter().all(|v| v.is_none()) {
                    if let Some(f) = s.val_ref.clone() {
                        s.vals = self.ref_values(&f, cur).into_iter().map(|x| x.0).collect();
                    }
                }
                if s.cats.iter().all(|c| c.is_empty()) {
                    if let Some(f) = s.cat_ref.clone() {
                        let v = self.ref_values(&f, cur);
                        s.cat_nums = v.iter().map(|x| x.0).collect();
                        s.cats = v.into_iter().map(|x| x.1).collect();
                        s.cat_fmt = None;
                    }
                }
                if s.xvals.iter().all(|v| v.is_none()) {
                    if let Some(f) = s.x_ref.clone() {
                        s.xvals = self.ref_values(&f, cur).into_iter().map(|x| x.0).collect();
                    }
                }
                if s.name.is_empty() {
                    if let Some(f) = s.name_ref.clone() {
                        s.name = self.ref_values(&f, cur).into_iter().map(|x| x.1).collect::<Vec<_>>().join(" ");
                    }
                }
            }
        }
        if chart.title_auto && chart.title.is_none() {
            let all: Vec<&crate::chart::Series> = chart.groups.iter().flat_map(|g| g.series.iter()).collect();
            if all.len() == 1 && !all[0].name.is_empty() {
                chart.title = Some(all[0].name.clone());
            }
        }
    }

    /// Values of a reference such as `'Sheet 1'!$B$2:$B$9` -> (number, display text)
    fn ref_values(&mut self, f: &str, cur: usize) -> Vec<(Option<f64>, String)> {
        let f = f.trim().trim_start_matches('(').trim_end_matches(')');
        let mut out = Vec::new();
        for part in f.split(',') {
            let (sheet_name, range) = match part.rfind('!') {
                Some(i) => (Some(part[..i].trim()), &part[i + 1..]),
                None => (None, part),
            };
            let idx = match sheet_name {
                Some(n) => {
                    let n = n.trim_matches('\'').replace("''", "'");
                    match self.sheets.iter().position(|s| s.name == n) {
                        Some(i) => i,
                        None => continue,
                    }
                }
                None => cur,
            };
            let Some(r) = parse_range(range) else { continue };
            self.load_cells(idx);
            let cells: Vec<(Value, u32)> = {
                let sh = self.loaded[idx].as_ref().unwrap();
                let mut v = Vec::new();
                for row in r.r0..=r.r1.min(r.r0 + 10000) {
                    for col in r.c0..=r.c1.min(r.c0 + 10000) {
                        match sh.cell(row, col) {
                            Some(c) => v.push((c.value.clone(), c.style)),
                            None => v.push((Value::Empty, 0)),
                        }
                    }
                }
                v
            };
            for (val, style) in cells {
                out.push(match val {
                    Value::Number(n) => {
                        let code = self.num_fmt_code(style);
                        (Some(n), crate::numfmt::format_number(n, &code, self.date1904).plain_text().trim().to_string())
                    }
                    Value::Str(s) => (s.trim().parse().ok(), s),
                    Value::Rich(r) => (None, r.iter().map(|x| x.text.as_str()).collect()),
                    Value::Bool(b) => (Some(b as i32 as f64), if b { "TRUE".into() } else { "FALSE".into() }),
                    Value::Error(e) => (None, e),
                    Value::Empty => (None, String::new()),
                });
            }
        }
        out
    }

    pub fn color(&self, c: &ColorSpec) -> Option<Color32> {
        let (r, g, b) = match *c {
            ColorSpec::Auto => return None,
            ColorSpec::Rgb(r, g, b) => (r, g, b),
            ColorSpec::Theme(i, tint) => {
                // theme index swaps light/dark pairs
                let idx = match i {
                    0 => 1,
                    1 => 0,
                    2 => 3,
                    3 => 2,
                    n => n as usize,
                };
                let base = *self.theme.colors.get(idx)?;
                apply_tint(base, tint)
            }
            ColorSpec::Indexed(i, tint) => {
                if i == 64 {
                    return Some(Color32::BLACK);
                }
                if i == 65 {
                    return Some(Color32::WHITE);
                }
                let v = *self.styles.indexed.get(i as usize).or(DEFAULT_INDEXED.get(i as usize))?;
                apply_tint(((v >> 16) as u8, (v >> 8) as u8, v as u8), tint)
            }
        };
        Some(Color32::from_rgb(r, g, b))
    }

    pub fn xf(&self, style: u32) -> &Xf {
        self.styles.xfs.get(style as usize).unwrap_or(&self.styles.xfs[0])
    }

    pub fn font(&self, i: usize) -> &Font {
        self.styles.fonts.get(i).unwrap_or(&self.styles.fonts[0])
    }

    pub fn fill_color(&self, style: u32) -> Option<Color32> {
        let xf = self.xf(style);
        match self.styles.fills.get(xf.fill)? {
            Fill::None => None,
            Fill::Pattern { kind, fg, bg } => {
                let fgc = self.color(fg).unwrap_or(Color32::BLACK);
                let bgc = self.color(bg).unwrap_or(Color32::WHITE);
                let density = match kind.as_str() {
                    "none" | "" => return None,
                    "solid" => 1.0,
                    "gray0625" => 0.0625,
                    "gray125" => 0.125,
                    "lightGray" => 0.25,
                    "mediumGray" => 0.5,
                    "darkGray" => 0.75,
                    _ => 0.5, // stripes / hatches approximated
                };
                if density >= 1.0 {
                    Some(fgc)
                } else {
                    Some(lerp(bgc, fgc, density))
                }
            }
            Fill::Gradient(stops) => stops.first().and_then(|c| self.color(c)),
        }
    }

    pub fn num_fmt_code(&self, style: u32) -> String {
        let id = self.xf(style).num_fmt;
        if let Some(c) = self.styles.num_fmts.get(&id) {
            return c.clone();
        }
        crate::numfmt::builtin(id).to_string()
    }
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

#[cfg(test)]
mod perf {
    #[test]
    fn load_time() {
        let Ok(p) = std::env::var("XLSX_PERF") else { return };
        let t = std::time::Instant::now();
        let mut wb = super::Workbook::open(std::fs::read(p).unwrap()).unwrap();
        let n = wb.sheets.len();
        for i in 0..n { wb.sheet(i); }
        eprintln!("loaded {} sheets in {:?}", n, t.elapsed());
    }
}
