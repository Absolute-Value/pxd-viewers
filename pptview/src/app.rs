//! Window: winit + softbuffer (CPU rendering, no GPU required).

use crate::render::{Presentation, Renderer};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

struct App {
    path: Option<PathBuf>,
    pres: Option<Presentation>,
    error: Option<String>,
    renderer: Renderer,
    idx: usize,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    cache: Option<(usize, u32, u32, Vec<u32>)>,
    /// show the start / about screen (F1) instead of the slide
    about: bool,
}

impl App {
    fn load(&mut self, p: PathBuf) {
        match Presentation::open(&p) {
            Ok(pr) => {
                self.pres = Some(pr);
                self.error = None;
            }
            Err(e) => {
                self.pres = None;
                self.error = Some(e);
            }
        }
        self.path = Some(p);
        self.idx = 0;
        self.cache = None;
        self.update_title();
    }

    fn count(&self) -> usize {
        self.pres.as_ref().map(|p| p.slides.len()).unwrap_or(0)
    }

    fn update_title(&self) {
        if let Some(w) = &self.window {
            let name = self.path.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "pptview".into());
            let t = match (&self.error, self.count()) {
                (Some(e), _) => format!("{name} - エラー: {e}"),
                (_, 0) => format!("{name} - pptview (.pptx をドロップしてください)"),
                (_, n) => format!("{name} - {}/{} - pptview", self.idx + 1, n),
            };
            w.set_title(&t);
        }
    }

    fn go(&mut self, i: isize) {
        let n = self.count() as isize;
        if n == 0 {
            return;
        }
        let ni = (self.idx as isize + i).clamp(0, n - 1) as usize;
        if ni != self.idx {
            self.idx = ni;
            self.update_title();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }

    fn goto(&mut self, i: usize) {
        if self.count() > 0 {
            self.idx = i.min(self.count() - 1);
            self.update_title();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }

    fn redraw(&mut self) {
        let n_slides = self.count();
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else { return };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if surface.resize(w, h).is_err() {
            return;
        }
        let (ww, wh) = (size.width, size.height);
        if self.about || n_slides == 0 {
            let scale = window.scale_factor() as f32;
            let frame = info_screen(&mut self.renderer, ww, wh, scale, self.error.as_deref(), n_slides > 0);
            if let Ok(mut buf) = surface.buffer_mut() {
                buf.copy_from_slice(&frame);
                let _ = buf.present();
            }
            return;
        }
        let valid = matches!(&self.cache, Some((i, cw, ch, _)) if *i == self.idx && *cw == ww && *ch == wh);
        if !valid {
            let mut frame = vec![0x0020_2020u32; (ww * wh) as usize];
            if let Some(pres) = &self.pres {
                if !pres.slides.is_empty() {
                    // fit slide in window (letterbox)
                    let ar = pres.cx / pres.cy;
                    let (mut sw, mut sh) = (ww as f32, ww as f32 / ar);
                    if sh > wh as f32 {
                        sh = wh as f32;
                        sw = sh * ar;
                    }
                    let pm = self.renderer.render(pres, self.idx, sw.round().max(1.0) as u32);
                    let ox = ((ww as f32 - pm.width() as f32) / 2.0).max(0.0) as u32;
                    let oy = ((wh as f32 - pm.height() as f32) / 2.0).max(0.0) as u32;
                    let data = pm.data();
                    for y in 0..pm.height().min(wh - oy) {
                        for x in 0..pm.width().min(ww - ox) {
                            let i = ((y * pm.width() + x) * 4) as usize;
                            let (r, g, b) = (data[i] as u32, data[i + 1] as u32, data[i + 2] as u32);
                            frame[((y + oy) * ww + x + ox) as usize] = (r << 16) | (g << 8) | b;
                        }
                    }
                }
            }
            self.cache = Some((self.idx, ww, wh, frame));
        }
        if let (Ok(mut buf), Some((_, _, _, frame))) = (surface.buffer_mut(), &self.cache) {
            buf.copy_from_slice(frame);
            let _ = buf.present();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("pptview").with_inner_size(winit::dpi::LogicalSize::new(1280.0, 760.0));
        // the icon embedded in the exe by build.rs
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::IconExtWindows;
            attrs.with_window_icon(winit::window::Icon::from_resource(1, None).ok())
        };
        let window = Rc::new(el.create_window(attrs).expect("window"));
        let ctx = softbuffer::Context::new(window.clone()).expect("softbuffer");
        let surface = softbuffer::Surface::new(&ctx, window.clone()).expect("surface");
        self.window = Some(window);
        self.surface = Some(surface);
        self.update_title();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::Resized(_) => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::DroppedFile(p) => {
                self.load(p);
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } if self.about => {
                self.about = false;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => match button {
                MouseButton::Left => self.go(1),
                MouseButton::Right => self.go(-1),
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if d < 0.0 {
                    self.go(1)
                } else if d > 0.0 {
                    self.go(-1)
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => match event.logical_key {
                Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown | NamedKey::PageDown | NamedKey::Space | NamedKey::Enter) => self.go(1),
                Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp | NamedKey::PageUp | NamedKey::Backspace) => self.go(-1),
                Key::Named(NamedKey::Home) => self.goto(0),
                Key::Named(NamedKey::End) => self.goto(usize::MAX),
                Key::Named(NamedKey::F5 | NamedKey::F11) => {
                    if let Some(w) = &self.window {
                        if w.fullscreen().is_some() {
                            w.set_fullscreen(None)
                        } else {
                            w.set_fullscreen(Some(Fullscreen::Borderless(None)))
                        }
                    }
                }
                Key::Named(NamedKey::F1) => {
                    self.about = !self.about;
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Key::Named(NamedKey::Escape) if self.about => {
                    self.about = false;
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Key::Named(NamedKey::Escape) => {
                    if let Some(w) = &self.window {
                        if w.fullscreen().is_some() {
                            w.set_fullscreen(None);
                        } else {
                            el.exit();
                        }
                    }
                }
                Key::Character(ref c) if c.as_str() == "n" => self.go(1),
                Key::Character(ref c) if c.as_str() == "p" => self.go(-1),
                _ => {}
            },
            _ => {}
        }
    }
}

pub fn run(path: Option<PathBuf>) {
    let event_loop = EventLoop::new().expect("event loop");
    let mut app = App { path: None, pres: None, error: None, renderer: Renderer::new(), idx: 0, window: None, surface: None, cache: None, about: false };
    if let Some(p) = path {
        app.load(p);
    }
    let _ = event_loop.run_app(&mut app);
}

pub const AUTHOR: &str = "Absolute-Value";
pub const URL: &str = "https://github.com/Absolute-Value/pxd-viewers";

/// Version shown to users: the release version when built by CI, else the crate version.
pub fn version() -> &'static str {
    option_env!("PXD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Start screen (no file) / about screen (F1): what to do, the keys, author and URL.
fn info_screen(r: &mut Renderer, w: u32, h: u32, scale: f32, error: Option<&str>, has_slides: bool) -> Vec<u32> {
    use crate::color::Rgba;
    use crate::text::EMU_PER_PT;
    use tiny_skia::{Color, Pixmap, Transform};
    let Some(mut pm) = Pixmap::new(w, h) else { return vec![0x0020_2020; (w * h) as usize] };
    pm.fill(Color::from_rgba8(0x20, 0x20, 0x20, 0xff));
    // simple_text works in pt and scales by EMU_PER_PT; undo that so 1 pt = 1 px * scale
    let xf = Transform::from_scale(scale / EMU_PER_PT, scale / EMU_PER_PT);
    let (cx, cy) = (w as f32 / scale / 2.0, h as f32 / scale / 2.0);
    let white = Rgba::WHITE;
    let grey = Rgba { r: 0.7, g: 0.7, b: 0.7, a: 1.0 };
    let red = Rgba { r: 1.0, g: 0.5, b: 0.45, a: 1.0 };
    let font = "Segoe UI";
    let mut lines: Vec<(String, f32, bool, Rgba)> = vec![(format!("pptview {}", version()), 26.0, true, white)];
    if let Some(e) = error {
        lines.push((format!("エラー: {e}"), 13.0, false, red));
    }
    if !has_slides {
        lines.push((".pptx ファイルをこのウィンドウにドラッグ＆ドロップしてください".into(), 14.0, false, white));
    }
    lines.push(("→ / ← : スライド移動    F5 : 全画面    F1 : この画面    Esc : 閉じる".into(), 12.0, false, grey));
    lines.push((String::new(), 10.0, false, grey));
    lines.push((format!("PXD Viewers  ©  {AUTHOR}"), 13.0, false, white));
    lines.push((URL.into(), 13.0, false, Rgba { r: 0.55, g: 0.75, b: 1.0, a: 1.0 }));
    lines.push(("License: CC BY-ND 4.0".into(), 11.0, false, grey));
    let total: f32 = lines.iter().map(|l| l.1 * 1.9).sum();
    let mut y = cy - total / 2.0;
    for (t, size, bold, col) in &lines {
        y += size * 0.95;
        if !t.is_empty() {
            r.text.simple_text(t, *size, *bold, *col, font, cx, y, 0.5, 0.0, xf, Some(&mut pm));
        }
        y += size * 0.95;
    }
    pm.data()
        .chunks_exact(4)
        .map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
}
