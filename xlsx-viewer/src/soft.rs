//! CPU rasterizer for egui's tessellated output (no GPU / OpenGL needed).
//!
//! Draws the triangle meshes that egui produces into a 0RGB `u32` frame buffer,
//! the format softbuffer presents. Blending follows egui's own GPU renderers:
//! premultiplied alpha, colors interpolated and blended in gamma space,
//! `out = texture * vertex_color`. Anti-aliasing comes from egui's feathering,
//! so each pixel is sampled once at its center.
//!
//! Vertices are snapped to 1/256 pixel and edge functions are evaluated in exact
//! integer arithmetic with a consistent tie rule, so two triangles that share an
//! edge (every rectangle is two of them) never draw the same pixel twice.

use egui::epaint::{ClippedPrimitive, ImageData, Primitive, TextureId, Vertex};
use egui::{Color32, TextureFilter, TexturesDelta};
use std::collections::HashMap;

const SUB: i64 = 256; // subpixel steps per pixel
const HALF: i64 = SUB / 2;

struct Texture {
    w: usize,
    h: usize,
    px: Vec<Color32>, // premultiplied, gamma space
    linear: bool,
}

#[derive(Default)]
pub struct Renderer {
    textures: HashMap<TextureId, Texture>,
}

impl Renderer {
    /// Apply new / changed textures. Call before [`Self::render`].
    pub fn set_textures(&mut self, delta: &TexturesDelta) {
        for (id, d) in &delta.set {
            let ImageData::Color(img) = &d.image;
            let linear = d.options.magnification == TextureFilter::Linear;
            match d.pos {
                None => {
                    self.textures.insert(*id, Texture { w: img.size[0], h: img.size[1], px: img.pixels.clone(), linear });
                }
                Some([x0, y0]) => {
                    let Some(t) = self.textures.get_mut(id) else { continue };
                    let [pw, ph] = img.size;
                    for y in 0..ph.min(t.h.saturating_sub(y0)) {
                        let n = pw.min(t.w.saturating_sub(x0));
                        let dst = (y0 + y) * t.w + x0;
                        t.px[dst..dst + n].copy_from_slice(&img.pixels[y * pw..y * pw + n]);
                    }
                }
            }
        }
    }

    /// Release textures egui no longer uses. Call after [`Self::render`].
    pub fn free_textures(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    /// Draw `prims` into `buf` (`w`×`h`, 0RGB), after clearing it to `clear`.
    ///
    /// The frame is drawn in horizontal bands small enough to stay in the CPU cache: a 4K frame
    /// buffer is 33 MB, and drawing a tall thin triangle (a grid line) over the whole frame would
    /// otherwise miss the cache on every row.
    pub fn render(&self, prims: &[ClippedPrimitive], ppp: f32, buf: &mut [u32], w: usize, h: usize, clear: Color32) {
        let bg = (clear.r() as u32) << 16 | (clear.g() as u32) << 8 | clear.b() as u32;

        // Triangles in drawing order, with their vertical extent in pixels.
        struct Tri<'a> {
            v: [&'a Vertex; 3],
            tex: Option<&'a Texture>,
            clip: usize,
            y0: i64,
            y1: i64,
        }
        let mut clips = Vec::new();
        let mut tris = Vec::new();
        for p in prims {
            let Primitive::Mesh(mesh) = &p.primitive else { continue };
            // clip rectangle in whole pixels, the same rounding as egui's GPU backends
            let c = p.clip_rect;
            let clip = Clip {
                x0: ((c.min.x * ppp).round().max(0.0) as i64).min(w as i64),
                y0: ((c.min.y * ppp).round().max(0.0) as i64).min(h as i64),
                x1: ((c.max.x * ppp).round().max(0.0) as i64).min(w as i64),
                y1: ((c.max.y * ppp).round().max(0.0) as i64).min(h as i64),
            };
            if clip.x0 >= clip.x1 || clip.y0 >= clip.y1 {
                continue;
            }
            let tex = self.textures.get(&mesh.texture_id);
            let is_font_tex = mesh.texture_id == TextureId::default();
            for tri in mesh.indices.chunks_exact(3) {
                let v = [
                    &mesh.vertices[tri[0] as usize],
                    &mesh.vertices[tri[1] as usize],
                    &mesh.vertices[tri[2] as usize],
                ];
                // Untextured shapes point at the white texel of the font atlas.
                let solid = is_font_tex && v.iter().all(|v| v.uv == egui::epaint::WHITE_UV);
                let tex = match (solid, tex) {
                    (true, _) => None,
                    (false, Some(t)) => Some(t),
                    (false, None) => continue, // texture not uploaded (yet)
                };
                let ys = v.map(|v| v.pos.y * ppp);
                let y0 = (ys[0].min(ys[1]).min(ys[2]).floor() as i64 - 1).max(clip.y0);
                let y1 = (ys[0].max(ys[1]).max(ys[2]).ceil() as i64 + 1).min(clip.y1);
                if y0 < y1 {
                    tris.push(Tri { v, tex, clip: clips.len(), y0, y1 });
                }
            }
            clips.push(clip);
        }

        // Bands are independent, so they are drawn on several threads.
        let band = (65536 / w.max(1)).clamp(8, 256);
        let bands: Vec<(i64, &mut [u32])> =
            buf[..w * h].chunks_mut(band * w).enumerate().map(|(i, c)| ((i * band) as i64, c)).collect();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(bands.len()).max(1);
        let mut groups: Vec<Vec<(i64, &mut [u32])>> = (0..threads).map(|_| Vec::new()).collect();
        for (i, b) in bands.into_iter().enumerate() {
            groups[i % threads].push(b);
        }
        let draw_bands = |group: Vec<(i64, &mut [u32])>| {
            for (by, rows) in group {
                rows.fill(bg);
                let be = by + (rows.len() / w) as i64;
                let mut target = Target { buf: rows, w, y0: by };
                for t in &tris {
                    if t.y1 <= by || t.y0 >= be {
                        continue;
                    }
                    let c = &clips[t.clip];
                    let clip = Clip { x0: c.x0, x1: c.x1, y0: c.y0.max(by), y1: c.y1.min(be) };
                    draw_triangle(&mut target, &clip, ppp, t.v, t.tex);
                }
            }
        };
        if threads == 1 {
            groups.into_iter().for_each(draw_bands);
        } else {
            std::thread::scope(|sc| {
                for g in groups {
                    sc.spawn(|| draw_bands(g));
                }
            });
        }
    }
}

struct Target<'a> {
    buf: &'a mut [u32],
    w: usize,
    /// frame row of buf[0]
    y0: i64,
}

struct Clip {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}

/// Edge function w(X, Y) = a*X + b*Y + c over subpixel coordinates.
#[derive(Clone, Copy)]
struct Edge {
    a: i64,
    b: i64,
    c: i64,
    /// whether points exactly on the edge belong to this triangle
    incl: bool,
}

impl Edge {
    fn new(p: (i64, i64), q: (i64, i64)) -> Self {
        // w = (q.x - p.x) * (Y - p.y) - (q.y - p.y) * (X - p.x)
        let a = p.1 - q.1;
        let b = q.0 - p.0;
        let c = -a * p.0 - b * p.1;
        // A shared edge appears with opposite coefficients in its two triangles,
        // so exactly one of them owns the pixels lying on it.
        Self { a, b, c, incl: a > 0 || (a == 0 && b > 0) }
    }
}

fn div_floor(n: i64, d: i64) -> i64 {
    // d > 0
    n.div_euclid(d)
}

fn div_ceil(n: i64, d: i64) -> i64 {
    -((-n).div_euclid(d))
}

/// One edge's limit on the pixel span of each row, stepped from row to row without division.
///
/// Column i (pixel center X = i*SUB + HALF) is inside when a*X + k(y) >= 0 (> 0 if not `incl`),
/// with k(y) = b*Y + c. The limit is floor(N/d) for N = ±(k + a*HALF), d = |a|*SUB, which changes
/// by a constant each row, so quotient and remainder can be carried along.
enum Limit {
    /// a == 0: the whole row is inside or outside
    Row { k: i64, step: i64, incl: bool },
    /// a != 0: lower (a > 0) or upper (a < 0) limit
    Col { q: i64, r: i64, dq: i64, dr: i64, d: i64, lower: bool, neg: bool },
}

impl Limit {
    fn new(e: &Edge, y0: i64) -> Self {
        let k = e.b * (y0 * SUB + HALF) + e.c + e.a * HALF;
        let step = e.b * SUB;
        if e.a == 0 {
            return Limit::Row { k, step, incl: e.incl };
        }
        let d = e.a.abs() * SUB;
        // a > 0, incl:   i >= ceil(-k/d)      = -floor(k/d)
        // a > 0, strict: i >= floor(-k/d) + 1
        // a < 0, incl:   i <= floor(k/d)
        // a < 0, strict: i <= ceil(k/d) - 1   = -floor(-k/d) - 1
        let lower = e.a > 0;
        let neg = !e.incl; // numerator is -k
        let (n, s) = if neg { (-k, -step) } else { (k, step) };
        Limit::Col { q: n.div_euclid(d), r: n.rem_euclid(d), dq: s.div_euclid(d), dr: s.rem_euclid(d), d, lower, neg }
    }

    /// Narrow [lo, hi] for the current row, then advance to the next row.
    #[inline]
    fn apply_and_step(&mut self, lo: &mut i64, hi: &mut i64) {
        match self {
            Limit::Row { k, step, incl } => {
                if !(if *incl { *k >= 0 } else { *k > 0 }) {
                    *lo = 1;
                    *hi = 0;
                }
                *k += *step;
            }
            Limit::Col { q, r, dq, dr, d, lower, neg } => {
                let f = *q; // floor(N/d)
                match (*lower, *neg) {
                    (true, false) => *lo = (*lo).max(-f),
                    (true, true) => *lo = (*lo).max(f + 1),
                    (false, false) => *hi = (*hi).min(f),
                    (false, true) => *hi = (*hi).min(-f - 1),
                }
                *q += *dq;
                *r += *dr;
                if *r >= *d {
                    *r -= *d;
                    *q += 1;
                }
            }
        }
    }
}

#[inline]
fn mul8(a: u32, b: u32) -> u32 {
    // a*b/255, rounded
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}

#[inline]
fn blend(dst: u32, r: u32, g: u32, b: u32, a: u32) -> u32 {
    if a >= 255 {
        return r << 16 | g << 8 | b;
    }
    let inv = 255 - a;
    let dr = (dst >> 16) & 0xff;
    let dg = (dst >> 8) & 0xff;
    let db = dst & 0xff;
    let r = (r + mul8(dr, inv)).min(255);
    let g = (g + mul8(dg, inv)).min(255);
    let b = (b + mul8(db, inv)).min(255);
    r << 16 | g << 8 | b
}

fn sample(t: &Texture, u: f32, v: f32) -> [u32; 4] {
    let fx = u * t.w as f32 - 0.5;
    let fy = v * t.h as f32 - 0.5;
    if !t.linear {
        let x = (fx + 0.5).floor().clamp(0.0, (t.w - 1) as f32) as usize;
        let y = (fy + 0.5).floor().clamp(0.0, (t.h - 1) as f32) as usize;
        let c = t.px[y * t.w + x];
        return [c.r() as u32, c.g() as u32, c.b() as u32, c.a() as u32];
    }
    let x0f = fx.floor();
    let y0f = fy.floor();
    let tx = ((fx - x0f) * 256.0) as u32;
    let ty = ((fy - y0f) * 256.0) as u32;
    let maxx = t.w as i64 - 1;
    let maxy = t.h as i64 - 1;
    let x0 = (x0f as i64).clamp(0, maxx) as usize;
    let x1 = (x0f as i64 + 1).clamp(0, maxx) as usize;
    let y0 = (y0f as i64).clamp(0, maxy) as usize;
    let y1 = (y0f as i64 + 1).clamp(0, maxy) as usize;
    let p00 = t.px[y0 * t.w + x0].to_array();
    let p10 = t.px[y0 * t.w + x1].to_array();
    let p01 = t.px[y1 * t.w + x0].to_array();
    let p11 = t.px[y1 * t.w + x1].to_array();
    let mut out = [0u32; 4];
    for i in 0..4 {
        let top = p00[i] as u32 * (256 - tx) + p10[i] as u32 * tx;
        let bot = p01[i] as u32 * (256 - tx) + p11[i] as u32 * tx;
        out[i] = (top * (256 - ty) + bot * ty + (1 << 15)) >> 16;
    }
    out
}

fn draw_triangle(t: &mut Target, clip: &Clip, ppp: f32, v: [&Vertex; 3], tex: Option<&Texture>) {
    let snap = |v: &Vertex| ((v.pos.x * ppp * SUB as f32).round() as i64, (v.pos.y * ppp * SUB as f32).round() as i64);
    let mut p = [snap(v[0]), snap(v[1]), snap(v[2])];
    let mut v = v;
    let mut area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[1].1 - p[0].1) * (p[2].0 - p[0].0);
    if area == 0 {
        return;
    }
    if area < 0 {
        p.swap(1, 2);
        v.swap(1, 2);
        area = -area;
    }
    // e0 is opposite vertex 0, etc.: w_i / area are the barycentric weights.
    let e = [Edge::new(p[1], p[2]), Edge::new(p[2], p[0]), Edge::new(p[0], p[1])];

    // pixel bounds (pixel i covers [i, i+1); its center is i + 0.5)
    let minx = p.iter().map(|q| q.0).min().unwrap();
    let maxx = p.iter().map(|q| q.0).max().unwrap();
    let miny = p.iter().map(|q| q.1).min().unwrap();
    let maxy = p.iter().map(|q| q.1).max().unwrap();
    let x_lo = div_floor(minx - HALF, SUB).max(clip.x0);
    let x_hi = div_ceil(maxx - HALF, SUB).min(clip.x1 - 1);
    let y_lo = div_floor(miny - HALF, SUB).max(clip.y0);
    let y_hi = div_ceil(maxy - HALF, SUB).min(clip.y1 - 1);
    if x_lo > x_hi || y_lo > y_hi {
        return;
    }

    let same_color = v[0].color == v[1].color && v[1].color == v[2].color;
    // Attributes as planes over pixel indices: f(x, y) = f0 + gx*x + gy*y (exact for a triangle).
    let inv_area = 1.0 / area as f64;
    let plane = |f: [f64; 3]| -> (f64, f64, f64) {
        let (d1, d2) = (f[1] - f[0], f[2] - f[0]);
        let gx = (d1 * e[1].a as f64 + d2 * e[2].a as f64) * SUB as f64 * inv_area;
        let gy = (d1 * e[1].b as f64 + d2 * e[2].b as f64) * SUB as f64 * inv_area;
        let k1 = (e[1].a * HALF + e[1].b * HALF + e[1].c) as f64;
        let k2 = (e[2].a * HALF + e[2].b * HALF + e[2].c) as f64;
        (f[0] + (d1 * k1 + d2 * k2) * inv_area, gx, gy)
    };
    // vertex colors in 16.16 fixed point
    const ONE: f64 = 65536.0;
    let mut cp = [(0i64, 0i64, 0i64); 4];
    if !same_color {
        for i in 0..4 {
            let (f0, gx, gy) = plane([0, 1, 2].map(|k| v[k].color.to_array()[i] as f64));
            cp[i] = (((f0 + 0.5) * ONE) as i64, (gx * ONE) as i64, (gy * ONE) as i64);
        }
    }
    let uvp = tex.map(|_| (plane([0, 1, 2].map(|k| v[k].uv.x as f64)), plane([0, 1, 2].map(|k| v[k].uv.y as f64))));
    let flat = v[0].color.to_array().map(|x| x as u32);

    let mut limits = [Limit::new(&e[0], y_lo), Limit::new(&e[1], y_lo), Limit::new(&e[2], y_lo)];
    for y in y_lo..=y_hi {
        let mut lo = x_lo;
        let mut hi = x_hi;
        for l in &mut limits {
            l.apply_and_step(&mut lo, &mut hi);
        }
        if lo > hi {
            continue;
        }
        let row = &mut t.buf[(y - t.y0) as usize * t.w..];
        if tex.is_none() && same_color {
            let [r, g, b, a] = flat;
            if a == 0 && r == 0 && g == 0 && b == 0 {
                return;
            }
            let span = &mut row[lo as usize..=hi as usize];
            if a >= 255 {
                span.fill(r << 16 | g << 8 | b);
            } else {
                for px in span {
                    *px = blend(*px, r, g, b, a);
                }
            }
            continue;
        }
        let mut col = [0i64; 4];
        let mut dcol = [0i64; 4];
        if !same_color {
            for i in 0..4 {
                let (f0, gx, gy) = cp[i];
                col[i] = f0 + gx * lo + gy * y;
                dcol[i] = gx;
            }
        }
        let (mut u, mut w, du, dw) = match uvp {
            Some(((u0, ux, uy), (w0, wx, wy))) => {
                (u0 + ux * lo as f64 + uy * y as f64, w0 + wx * lo as f64 + wy * y as f64, ux, wx)
            }
            None => (0.0, 0.0, 0.0, 0.0),
        };
        for px in &mut row[lo as usize..=hi as usize] {
            let mut c = flat;
            if !same_color {
                for i in 0..4 {
                    c[i] = (col[i] >> 16).clamp(0, 255) as u32;
                    col[i] += dcol[i];
                }
            }
            if let Some(tx) = tex {
                let s = sample(tx, u as f32, w as f32);
                for i in 0..4 {
                    c[i] = mul8(c[i], s[i]);
                }
                u += du;
                w += dw;
            }
            if c[3] != 0 || c[0] != 0 || c[1] != 0 || c[2] != 0 {
                *px = blend(*px, c[0], c[1], c[2], c[3]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::{Mesh, WHITE_UV};
    use egui::{Pos2, Rect};

    fn lcg(seed: &mut u64) -> f32 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 33) as f32) / (1u64 << 31) as f32
    }

    /// Triangle fans of random convex polygons, drawn with 50% black on white:
    /// every pixel must be drawn at most once, and pixels well inside exactly once.
    #[test]
    fn shared_edges_are_drawn_once() {
        let (w, h) = (300usize, 700usize); // several bands
        let mut seed = 7u64;
        for _ in 0..200 {
            let (cx, cy) = (40.0 + lcg(&mut seed) * 220.0, 40.0 + lcg(&mut seed) * 620.0);
            let r = 5.0 + lcg(&mut seed) * 35.0;
            let n = 3 + (lcg(&mut seed) * 9.0) as usize;
            let rot = lcg(&mut seed) * 6.3;
            let pts: Vec<Pos2> = (0..n)
                .map(|i| {
                    let a = rot + i as f32 * std::f32::consts::TAU / n as f32;
                    // quarter-pixel positions put many pixel centers exactly on edges
                    Pos2::new(((cx + r * a.cos()) * 4.0).round() / 4.0, ((cy + r * a.sin()) * 4.0).round() / 4.0)
                })
                .collect();
            let mut mesh = Mesh::default();
            let col = Color32::from_black_alpha(128);
            for p in &pts {
                mesh.vertices.push(Vertex { pos: *p, uv: WHITE_UV, color: col });
            }
            for i in 1..n as u32 - 1 {
                mesh.indices.extend([0, i, i + 1]);
            }
            let prims = [ClippedPrimitive {
                clip_rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(w as f32, h as f32)),
                primitive: Primitive::Mesh(mesh),
            }];
            let mut buf = vec![0u32; w * h];
            Renderer::default().render(&prims, 1.0, &mut buf, w, h, Color32::WHITE);
            let once = mul8(0xff, 255 - 128); // white under one layer of 50% black
            for y in 0..h {
                for x in 0..w {
                    let v = buf[y * w + x] & 0xff;
                    assert!(v == 0xff || v == once, "pixel ({x},{y}) drawn more than once: {v}");
                    // well inside (1 px from every edge) => drawn
                    let c = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let inside = (0..n).all(|i| {
                        let (a, b) = (pts[i], pts[(i + 1) % n]);
                        let d = (b - a).normalized();
                        let cross = d.x * (c.y - a.y) - d.y * (c.x - a.x);
                        cross > 1.0
                    });
                    if inside {
                        assert_eq!(v, once, "pixel ({x},{y}) inside the polygon not drawn");
                    }
                }
            }
        }
    }
}
