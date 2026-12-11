//! DrawingML colour resolution (srgbClr, schemeClr, sysClr, prstClr ... + modifiers).

use roxmltree::Node;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const WHITE: Rgba = Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

    pub fn from_hex(s: &str) -> Option<Rgba> {
        if s.len() < 6 {
            return None;
        }
        let v = u32::from_str_radix(&s[..6], 16).ok()?;
        Some(Rgba {
            r: ((v >> 16) & 0xff) as f32 / 255.0,
            g: ((v >> 8) & 0xff) as f32 / 255.0,
            b: (v & 0xff) as f32 / 255.0,
            a: 1.0,
        })
    }

    pub fn to_skia(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba(
            self.r.clamp(0.0, 1.0),
            self.g.clamp(0.0, 1.0),
            self.b.clamp(0.0, 1.0),
            self.a.clamp(0.0, 1.0),
        )
        .unwrap_or(tiny_skia::Color::BLACK)
    }

    pub fn scale_rgb(self, f: f32) -> Rgba {
        Rgba { r: (self.r * f).min(1.0), g: (self.g * f).min(1.0), b: (self.b * f).min(1.0), a: self.a }
    }
}

/// Theme colour scheme plus the colour map in effect for the current slide.
#[derive(Clone, Default, Debug)]
pub struct ColorCtx {
    pub scheme: HashMap<String, Rgba>,
    pub map: HashMap<String, String>,
}

impl ColorCtx {
    pub fn scheme_color(&self, name: &str) -> Rgba {
        let mapped = self.map.get(name).map(|s| s.as_str()).unwrap_or(name);
        let mapped = match mapped {
            // if no clrMap entry, fall back to defaults
            "bg1" => "lt1",
            "tx1" => "dk1",
            "bg2" => "lt2",
            "tx2" => "dk2",
            m => m,
        };
        self.scheme.get(mapped).copied().unwrap_or(Rgba::BLACK)
    }
}

fn pct(n: &Node) -> f32 {
    n.attribute("val").and_then(|v| v.trim_end_matches('%').parse::<f32>().ok()).unwrap_or(0.0) / 100000.0
}

/// Parse a colour element (a:srgbClr etc). `ph` is the placeholder colour for phClr.
pub fn parse_color(n: Node, cc: &ColorCtx, ph: Option<Rgba>) -> Option<Rgba> {
    let base = match n.tag_name().name() {
        "srgbClr" => Rgba::from_hex(n.attribute("val")?)?,
        "scrgbClr" => {
            let f = |a: &str| n.attribute(a).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100000.0;
            Rgba { r: lin_to_srgb(f("r")), g: lin_to_srgb(f("g")), b: lin_to_srgb(f("b")), a: 1.0 }
        }
        "sysClr" => n
            .attribute("lastClr")
            .and_then(Rgba::from_hex)
            .unwrap_or(match n.attribute("val") {
                Some("window") => Rgba::WHITE,
                _ => Rgba::BLACK,
            }),
        "schemeClr" => {
            let v = n.attribute("val")?;
            if v == "phClr" { ph.unwrap_or(Rgba::BLACK) } else { cc.scheme_color(v) }
        }
        "prstClr" => preset_color(n.attribute("val").unwrap_or("black")),
        "hslClr" => {
            let h = n.attribute("hue").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 60000.0 / 360.0;
            let s = n.attribute("sat").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100000.0;
            let l = n.attribute("lum").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100000.0;
            let (r, g, b) = hsl_to_rgb(h, s, l);
            Rgba { r, g, b, a: 1.0 }
        }
        _ => return None,
    };
    Some(apply_mods(base, n))
}

/// Find the first colour child of `n` and parse it.
pub fn child_color(n: Node, cc: &ColorCtx, ph: Option<Rgba>) -> Option<Rgba> {
    n.children().filter(|c| c.is_element()).find_map(|c| parse_color(c, cc, ph))
}

fn apply_mods(mut c: Rgba, n: Node) -> Rgba {
    for m in n.children().filter(|c| c.is_element()) {
        let v = pct(&m);
        match m.tag_name().name() {
            "alpha" => c.a = v,
            "alphaMod" => c.a *= v,
            "alphaOff" => c.a += v,
            "lumMod" | "lumOff" | "satMod" | "satOff" | "hueMod" | "hueOff" | "lum" | "sat" | "hue" => {
                let (mut h, mut s, mut l) = rgb_to_hsl(c.r, c.g, c.b);
                match m.tag_name().name() {
                    "lumMod" => l *= v,
                    "lumOff" => l += v,
                    "lum" => l = v,
                    "satMod" => s *= v,
                    "satOff" => s += v,
                    "sat" => s = v,
                    "hueMod" => h = (h * v).rem_euclid(1.0),
                    "hueOff" => {
                        let deg = m.attribute("val").and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0) / 60000.0;
                        h = (h + deg / 360.0).rem_euclid(1.0)
                    }
                    "hue" => {
                        let deg = m.attribute("val").and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0) / 60000.0;
                        h = (deg / 360.0).rem_euclid(1.0)
                    }
                    _ => {}
                }
                let (r, g, b) = hsl_to_rgb(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
                c.r = r;
                c.g = g;
                c.b = b;
            }
            "shade" => {
                c.r = lin_to_srgb(srgb_to_lin(c.r) * v);
                c.g = lin_to_srgb(srgb_to_lin(c.g) * v);
                c.b = lin_to_srgb(srgb_to_lin(c.b) * v);
            }
            "tint" => {
                let t = |x: f32| lin_to_srgb(1.0 - (1.0 - srgb_to_lin(x)) * v);
                c.r = t(c.r);
                c.g = t(c.g);
                c.b = t(c.b);
            }
            "comp" => {
                let (h, s, l) = rgb_to_hsl(c.r, c.g, c.b);
                let (r, g, b) = hsl_to_rgb((h + 0.5).rem_euclid(1.0), s, l);
                c.r = r;
                c.g = g;
                c.b = b;
            }
            "inv" => {
                c.r = 1.0 - c.r;
                c.g = 1.0 - c.g;
                c.b = 1.0 - c.b;
            }
            "gray" => {
                let y = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
                c.r = y;
                c.g = y;
                c.b = y;
            }
            "redMod" => c.r = lin_to_srgb(srgb_to_lin(c.r) * v),
            "greenMod" => c.g = lin_to_srgb(srgb_to_lin(c.g) * v),
            "blueMod" => c.b = lin_to_srgb(srgb_to_lin(c.b) * v),
            "red" => c.r = lin_to_srgb(v),
            "green" => c.g = lin_to_srgb(v),
            "blue" => c.b = lin_to_srgb(v),
            _ => {}
        }
        c.r = c.r.clamp(0.0, 1.0);
        c.g = c.g.clamp(0.0, 1.0);
        c.b = c.b.clamp(0.0, 1.0);
        c.a = c.a.clamp(0.0, 1.0);
    }
    c
}

pub fn srgb_to_lin(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
pub fn lin_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

pub fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-6 {
        return (0.0, 0.0, l);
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
    (h / 6.0, s, l)
}

pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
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
    (f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

fn preset_color(name: &str) -> Rgba {
    let hex = match name {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "green" => "008000",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "cyan" | "aqua" => "00FFFF",
        "magenta" | "fuchsia" => "FF00FF",
        "gray" | "grey" => "808080",
        "darkGray" | "dkGray" => "A9A9A9",
        "lightGray" | "ltGray" => "D3D3D3",
        "silver" => "C0C0C0",
        "orange" => "FFA500",
        "purple" => "800080",
        "navy" => "000080",
        "teal" => "008080",
        "maroon" => "800000",
        "olive" => "808000",
        "lime" => "00FF00",
        "brown" => "A52A2A",
        "pink" => "FFC0CB",
        "gold" => "FFD700",
        "darkBlue" | "dkBlue" => "00008B",
        "darkRed" | "dkRed" => "8B0000",
        "darkGreen" | "dkGreen" => "006400",
        "lightBlue" | "ltBlue" => "ADD8E6",
        "skyBlue" => "87CEEB",
        "indigo" => "4B0082",
        "violet" => "EE82EE",
        "tan" => "D2B48C",
        "beige" => "F5F5DC",
        "coral" => "FF7F50",
        "salmon" => "FA8072",
        "crimson" => "DC143C",
        "khaki" => "F0E68C",
        "orchid" => "DA70D6",
        "plum" => "DDA0DD",
        "turquoise" => "40E0D0",
        "steelBlue" => "4682B4",
        "royalBlue" => "4169E1",
        "slateGray" => "708090",
        "forestGreen" => "228B22",
        "seaGreen" => "2E8B57",
        "chocolate" => "D2691E",
        "tomato" => "FF6347",
        "orangeRed" => "FF4500",
        "dodgerBlue" => "1E90FF",
        "lavender" => "E6E6FA",
        "ivory" => "FFFFF0",
        _ => "000000",
    };
    Rgba::from_hex(hex).unwrap()
}
