//! Window chrome drawn on the CPU: the toolbar and the start / about screen.
//! Colours, sizes and words follow docs/design.md, shared with xlsx-viewer and docx-viewer.
//! All layout is in logical pixels; `s` is the window's scale factor.

use crate::color::Rgba;
use crate::render::Renderer;
use crate::text::EMU_PER_PT;
use tiny_skia::{Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

pub const AUTHOR: &str = "Absolute-Value";
pub const URL: &str = "https://github.com/Absolute-Value/pxd-viewers";

/// Version shown to users: the release version when built by CI, else the crate version.
pub fn version() -> &'static str {
    option_env!("PXD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

pub const DESK: u32 = 0xDDE2E6;
pub const PAPER: u32 = 0xFFFFFF;
const INK: u32 = 0x22303C;
const MUTED: u32 = 0x5B6873;
const RULE: u32 = 0xC3CBD2;
const HOVER: u32 = 0xEEF1F3;
const ACCENT: u32 = 0xC8553D;
const ACCENT_HOVER: u32 = 0xD4644C;
const ERROR: u32 = 0xA33A2B;

pub const BAR_H: f32 = 36.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Open,
    Prev,
    Next,
    Fullscreen,
    Link,
    Close,
    Update,
}

/// The update button: label, and how it looks / whether it can be pressed.
pub struct UpdateButton {
    pub label: String,
    pub style: UpdateStyle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UpdateStyle {
    /// accent, can be pressed ("v1.2.3 に更新")
    Primary,
    /// accent, waiting ("更新を準備中…")
    Busy,
    /// error colour ("更新できませんでした")
    Failed,
}

/// A clickable area in logical pixels.
#[derive(Clone, Copy)]
pub struct Hit {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub action: Action,
}

impl Hit {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

fn rgba(c: u32) -> Rgba {
    Rgba { r: ((c >> 16) & 255) as f32 / 255.0, g: ((c >> 8) & 255) as f32 / 255.0, b: (c & 255) as f32 / 255.0, a: 1.0 }
}

fn paint(c: u32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255);
    p.anti_alias = true;
    p
}

struct Canvas<'a> {
    pm: &'a mut Pixmap,
    s: f32,
    /// offset of this pixmap in the window, logical px
    oy: f32,
}

impl Canvas<'_> {
    fn xf(&self) -> Transform {
        Transform::from_scale(self.s / EMU_PER_PT, self.s / EMU_PER_PT).post_translate(0.0, -self.oy * self.s)
    }

    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: u32) {
        let s = self.s;
        if let Some(r) = Rect::from_xywh(x * s, (y - self.oy) * s, w * s, h * s) {
            self.pm.fill_rect(r, &paint(c), Transform::identity(), None);
        }
    }

    fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32) -> Option<tiny_skia::Path> {
        let s = self.s;
        let (x, y, w, h, r) = (x * s, (y - self.oy) * s, w * s, h * s, (rad * s).min(w * s / 2.0).min(h * s / 2.0));
        let k = r * 0.4477; // 1 - 0.5523: cubic approximation of a quarter circle
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
        pb.line_to(x, y + r);
        pb.cubic_to(x, y + k, x + k, y, x + r, y);
        pb.close();
        pb.finish()
    }

    fn fill_round(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: u32) {
        if let Some(p) = self.rounded(x, y, w, h, rad) {
            self.pm.fill_path(&p, &paint(c), tiny_skia::FillRule::Winding, Transform::identity(), None);
        }
    }

    fn stroke_round(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: u32) {
        // 1 px line centred half a pixel inside the box, so it stays crisp
        let half = 0.5 / self.s;
        if let Some(p) = self.rounded(x + half, y + half, w - 2.0 * half, h - 2.0 * half, rad) {
            let st = Stroke { width: 1.0, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c), &st, Transform::identity(), None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, r: &mut Renderer, t: &str, size: f32, bold: bool, c: u32, x: f32, y: f32, ha: f32) -> f32 {
        let xf = self.xf();
        r.text.ui_text(t, size, bold, rgba(c), x, y, ha, xf, Some(self.pm))
    }
}

fn measure(r: &mut Renderer, t: &str, size: f32, bold: bool) -> f32 {
    r.text.ui_text(t, size, bold, rgba(INK), 0.0, 0.0, 0.0, Transform::identity(), None)
}

/// Toolbar: [strip P] file name ……… 3 / 12 | 前へ 次へ | 全画面 | ファイルを開く | © author
/// Drawn into `pm` (window width × BAR_H); returns the buttons.
#[allow(clippy::too_many_arguments)]
pub fn toolbar(
    r: &mut Renderer,
    pm: &mut Pixmap,
    s: f32,
    w: f32,
    name: &str,
    page: Option<(usize, usize)>,
    update: Option<&UpdateButton>,
    hover: Option<Action>,
) -> Vec<Hit> {
    let mut c = Canvas { pm, s, oy: 0.0 };
    let mut hits = Vec::new();
    c.fill(0.0, 0.0, w, BAR_H, PAPER);
    c.fill(0.0, BAR_H - 1.0, w, 1.0, RULE);
    c.fill(0.0, 0.0, 4.0, BAR_H - 1.0, ACCENT);
    let cy = BAR_H / 2.0 - 0.5;
    let pw = c.text(r, "P", 15.0, true, ACCENT, 16.0, cy, 0.0);
    let name_x = 16.0 + pw + 14.0;

    // narrow windows: hide the least needed parts first (docs/design.md)
    let (show_credit, show_page, show_full) = (w >= 900.0, w >= 680.0, w >= 560.0);

    // right side, laid out from the right edge
    let mut x = w - 10.0;
    if show_credit {
        let cw = measure(r, &format!("© {AUTHOR}"), 12.0, false);
        c.text(r, &format!("© {AUTHOR}"), 12.0, false, if hover == Some(Action::Link) { INK } else { MUTED }, x, cy, 1.0);
        hits.push(Hit { x0: x - cw, y0: 0.0, x1: x, y1: BAR_H, action: Action::Link });
        x -= cw + 10.0;
    }
    let mut buttons = vec![("ファイルを開く", Action::Open)];
    if page.is_some() {
        if show_full {
            buttons.push(("全画面", Action::Fullscreen));
        }
        buttons.extend([("次へ", Action::Next), ("前へ", Action::Prev)]);
    }
    // update button, left of 「ファイルを開く」 (never hidden)
    let mut first = true;
    for (label, action) in buttons {
        let bw = measure(r, label, 13.0, false) + 20.0;
        x -= bw;
        let bg = if hover == Some(action) { HOVER } else { PAPER };
        c.fill_round(x, 5.0, bw, 26.0, 4.0, bg);
        c.stroke_round(x, 5.0, bw, 26.0, 4.0, RULE);
        c.text(r, label, 13.0, false, INK, x + bw / 2.0, cy, 0.5);
        hits.push(Hit { x0: x, y0: 5.0, x1: x + bw, y1: 31.0, action });
        x -= if action == Action::Next { 2.0 } else { 6.0 };
        if std::mem::take(&mut first) {
            if let Some(u) = update {
                let bold = u.style != UpdateStyle::Failed;
                let bw = measure(r, &u.label, 13.0, bold) + 20.0;
                x -= bw;
                match u.style {
                    UpdateStyle::Primary | UpdateStyle::Busy => {
                        let fill = if u.style == UpdateStyle::Busy {
                            0xD99485 // accent at 70 %
                        } else if hover == Some(Action::Update) {
                            ACCENT_HOVER
                        } else {
                            ACCENT
                        };
                        c.fill_round(x, 5.0, bw, 26.0, 4.0, fill);
                        c.text(r, &u.label, 13.0, true, 0xFFFFFF, x + bw / 2.0, cy, 0.5);
                    }
                    UpdateStyle::Failed => {
                        c.fill_round(x, 5.0, bw, 26.0, 4.0, if hover == Some(Action::Update) { HOVER } else { PAPER });
                        c.stroke_round(x, 5.0, bw, 26.0, 4.0, RULE);
                        c.text(r, &u.label, 13.0, false, ERROR, x + bw / 2.0, cy, 0.5);
                    }
                }
                if u.style != UpdateStyle::Busy {
                    hits.push(Hit { x0: x, y0: 5.0, x1: x + bw, y1: 31.0, action: Action::Update });
                }
                x -= 6.0;
            }
        }
    }
    if let (Some((i, n)), true) = (page, show_page) {
        let t = format!("{} / {}", i + 1, n);
        x -= 4.0;
        let tw = c.text(r, &t, 13.0, false, MUTED, x, cy, 1.0);
        x -= tw + 10.0;
    }

    // file name, shortened with "…" if it would run into the buttons
    let room = x - name_x;
    if !name.is_empty() && room > 20.0 {
        let t = fit_with_ellipsis(r, name, 13.0, true, room);
        if !t.is_empty() {
            c.text(r, &t, 13.0, true, INK, name_x, cy, 0.0);
        }
    }
    hits
}

/// The longest start of `t` (plus "…" when cut) that fits in `room` pt; empty if not even "…" fits.
fn fit_with_ellipsis(r: &mut Renderer, t: &str, size: f32, bold: bool, room: f32) -> String {
    if measure(r, t, size, bold) <= room {
        return t.to_string();
    }
    let chars: Vec<char> = t.chars().collect();
    // binary search on the number of characters kept
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "…";
        if measure(r, &cand, size, bold) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let out: String = chars[..lo].iter().collect::<String>() + "…";
    if measure(r, &out, size, bold) <= room { out } else { String::new() }
}

pub enum Screen<'a> {
    /// no file (or it could not be opened)
    Start { error: Option<&'a str> },
    /// F1
    About,
}

/// Start / about screen filling `pm`, which sits at logical y = `top` in the window.
#[allow(clippy::too_many_arguments)]
pub fn screen(r: &mut Renderer, pm: &mut Pixmap, s: f32, top: f32, w: f32, h: f32, what: Screen, hover: Option<Action>) -> Vec<Hit> {
    let mut c = Canvas { pm, s, oy: top };
    let mut hits = Vec::new();
    c.fill(0.0, top, w, h, PAPER);
    let (line, error) = match &what {
        Screen::Start { error } => (".pptx ファイルをここにドロップするか、「ファイルを開く」を押してください。", *error),
        Screen::About => ("→ ← : スライドを移動　F5 : 全画面　F1 : この画面　Esc : 閉じる", None),
    };
    let error = error.map(|e| format!("開けませんでした: {e}"));
    let block_h = 64.0 + 18.0 + 28.0 + 8.0 + 22.0 + if error.is_some() { 30.0 } else { 0.0 } + 20.0 + 34.0 + 40.0 + 3.0 * 21.0;
    let cx = w / 2.0;
    let mut y = top + ((h - block_h) / 2.0).max(16.0);

    // mark
    c.fill_round(cx - 32.0, y, 64.0, 64.0, 12.0, ACCENT);
    c.text(r, "P", 34.0, true, 0xFFFFFF, cx, y + 32.0, 0.5);
    y += 64.0 + 18.0;

    // "pptview 1.2.3"
    let name_w = measure(r, "pptview ", 22.0, true);
    let ver_w = measure(r, version(), 13.0, false);
    let x0 = cx - (name_w + ver_w) / 2.0;
    c.text(r, "pptview ", 22.0, true, INK, x0, y + 14.0, 0.0);
    c.text(r, version(), 13.0, false, MUTED, x0 + name_w, y + 17.0, 0.0);
    y += 28.0 + 8.0;

    c.text(r, line, 14.0, false, INK, cx, y + 11.0, 0.5);
    y += 22.0;
    if let Some(e) = &error {
        c.text(r, e, 14.0, false, ERROR, cx, y + 19.0, 0.5);
        y += 30.0;
    }
    y += 20.0;

    // primary button: open a file (start) / close (about)
    let (label, action) = match what {
        Screen::Start { .. } => ("ファイルを開く", Action::Open),
        Screen::About => ("閉じる", Action::Close),
    };
    let bw = measure(r, label, 13.0, true) + 36.0;
    let bx = cx - bw / 2.0;
    let fill = if hover == Some(action) { ACCENT_HOVER } else { ACCENT };
    c.fill_round(bx, y, bw, 34.0, 4.0, fill);
    c.text(r, label, 13.0, true, 0xFFFFFF, cx, y + 17.0, 0.5);
    hits.push(Hit { x0: bx, y0: y, x1: bx + bw, y1: y + 34.0, action });
    y += 34.0 + 40.0;

    // credit
    c.text(r, &format!("PXD Viewers © {AUTHOR}"), 12.0, false, MUTED, cx, y + 10.0, 0.5);
    y += 21.0;
    let uw = c.text(r, URL, 12.0, false, if hover == Some(Action::Link) { INK } else { MUTED }, cx, y + 10.0, 0.5);
    c.fill(cx - uw / 2.0, y + 17.0, uw, 1.0, if hover == Some(Action::Link) { INK } else { MUTED });
    hits.push(Hit { x0: cx - uw / 2.0, y0: y, x1: cx + uw / 2.0, y1: y + 20.0, action: Action::Link });
    y += 21.0;
    c.text(r, "ライセンス: CC BY-ND 4.0", 12.0, false, MUTED, cx, y + 10.0, 0.5);
    hits
}

/// Open the project page in the default browser.
pub fn open_url() {
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", URL]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(URL).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(URL).spawn();
}
