//! Window: winit + softbuffer (CPU rendering, no GPU required).
//!
//! Windowed: toolbar on top, the slide on the desk colour (docs/design.md).
//! Full screen: the slide on black, no toolbar, as in a presentation.

use crate::chrome::{self, Action, Hit, Screen, UpdateButton, UpdateStyle, BAR_H};
use std::sync::{Arc, Mutex};
use crate::render::{Presentation, Renderer};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Cursor, CursorIcon, Fullscreen, Window, WindowId};

/// State of the update button (shared with the update threads).
enum Update {
    None,
    Available(pxd_update::Release),
    Busy,
    Failed(String),
    /// the installer is running: close
    Done,
}

/// Slide rendering cache: (slide index, window w, h, full screen, pixels of the area below the toolbar)
type Cache = (usize, u32, u32, bool, Vec<u32>);

struct App {
    path: Option<PathBuf>,
    pres: Option<Presentation>,
    error: Option<String>,
    renderer: Renderer,
    idx: usize,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    cache: Option<Cache>,
    /// show the about screen (F1) instead of the slide
    about: bool,
    /// clickable areas of the last frame, logical px
    hits: Vec<Hit>,
    hover: Option<Action>,
    cursor: (f32, f32),
    modifiers: ModifiersState,
    /// size from the last Resized event (inner_size() can lag behind it on X11)
    size: Option<winit::dpi::PhysicalSize<u32>>,
    update: Arc<Mutex<Update>>,
    /// wakes the event loop when an update thread changed `update`
    proxy: EventLoopProxy<()>,
}

fn blit_rgba(frame: &mut [u32], fw: u32, pm: &tiny_skia::Pixmap, ox: u32, oy: u32) {
    let data = pm.data();
    let fh = frame.len() as u32 / fw.max(1);
    for y in 0..pm.height().min(fh.saturating_sub(oy)) {
        for x in 0..pm.width().min(fw.saturating_sub(ox)) {
            let i = ((y * pm.width() + x) * 4) as usize;
            let (r, g, b) = (data[i] as u32, data[i + 1] as u32, data[i + 2] as u32);
            frame[((y + oy) * fw + x + ox) as usize] = (r << 16) | (g << 8) | b;
        }
    }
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
        self.about = false;
        self.update_title();
        self.request_redraw();
    }

    fn pick_file(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("PowerPoint", &["pptx", "pptm", "ppsx", "ppsm", "potx"]).pick_file() {
            self.load(p);
        }
    }

    fn count(&self) -> usize {
        self.pres.as_ref().map(|p| p.slides.len()).unwrap_or(0)
    }

    fn file_name(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    }

    /// "file - pptview", the same form as the other viewers
    fn update_title(&self) {
        if let Some(w) = &self.window {
            let name = self.file_name();
            w.set_title(&if name.is_empty() { "pptview".to_string() } else { format!("{name} - pptview") });
        }
    }

    fn request_redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn fullscreen(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.fullscreen().is_some())
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(w) = &self.window {
            if w.fullscreen().is_some() {
                w.set_fullscreen(None)
            } else {
                w.set_fullscreen(Some(Fullscreen::Borderless(None)))
            }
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
            self.request_redraw();
        }
    }

    fn goto(&mut self, i: usize) {
        if self.count() > 0 {
            self.idx = i.min(self.count() - 1);
            self.request_redraw();
        }
    }

    fn act(&mut self, a: Action) {
        match a {
            Action::Open => self.pick_file(),
            Action::Prev => self.go(-1),
            Action::Next => self.go(1),
            Action::Fullscreen => self.toggle_fullscreen(),
            Action::Link => chrome::open_url(),
            Action::Close => {
                self.about = false;
                self.request_redraw();
            }
            Action::Update => {
                let mut st = self.update.lock().unwrap();
                match std::mem::replace(&mut *st, Update::Busy) {
                    Update::Available(r) => {
                        let (shared, proxy) = (self.update.clone(), self.proxy.clone());
                        pxd_update::install_in_background(r, "pptview.exe", self.path.clone(), move |res| {
                            *shared.lock().unwrap() = match res {
                                Ok(()) => Update::Done,
                                Err(e) => Update::Failed(e),
                            };
                            let _ = proxy.send_event(());
                        });
                    }
                    Update::Failed(e) => {
                        pxd_update::open_release_page();
                        *st = Update::Failed(e);
                    }
                    other => *st = other,
                }
                drop(st);
                self.request_redraw();
            }
        }
    }

    fn hit_at(&self, x: f32, y: f32) -> Option<Action> {
        self.hits.iter().find(|h| h.contains(x, y)).map(|h| h.action)
    }

    fn set_hover(&mut self, a: Option<Action>) {
        if a != self.hover {
            self.hover = a;
            if let Some(w) = &self.window {
                w.set_cursor(Cursor::Icon(if a.is_some() { CursorIcon::Pointer } else { CursorIcon::Default }));
            }
            self.request_redraw();
        }
    }

    fn redraw(&mut self) {
        let n_slides = self.count();
        let full = self.fullscreen();
        let name = self.file_name();
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else { return };
        let size = self.size.unwrap_or_else(|| window.inner_size());
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if surface.resize(w, h).is_err() {
            return;
        }
        let (ww, wh) = (size.width, size.height);
        let s = window.scale_factor() as f32;
        let (lw, lh) = (ww as f32 / s, wh as f32 / s);
        // toolbar height in device pixels (none in full screen)
        let bar = if full { 0 } else { ((BAR_H * s).round() as u32).min(wh) };
        let body_h = wh - bar;
        let mut hits = Vec::new();
        let mut frame = vec![0u32; (ww * wh) as usize];

        if self.about || n_slides == 0 {
            if let Some(mut pm) = tiny_skia::Pixmap::new(ww, body_h.max(1)) {
                let what = if self.about { Screen::About } else { Screen::Start { error: self.error.as_deref() } };
                hits.extend(chrome::screen(&mut self.renderer, &mut pm, s, bar as f32 / s, lw, lh - bar as f32 / s, what, self.hover));
                blit_rgba(&mut frame, ww, &pm, 0, bar);
            }
        } else {
            let valid = matches!(&self.cache, Some((i, cw, ch, f, _)) if *i == self.idx && *cw == ww && *ch == wh && *f == full);
            if !valid {
                let bg = if full { 0x0000_0000 } else { chrome::DESK };
                let mut body = vec![bg; (ww * body_h) as usize];
                if let Some(pres) = &self.pres {
                    // fit the slide (letterbox), with a margin on the desk when windowed
                    let m = if full { 0.0 } else { (16.0 * s).round() };
                    let (aw, ah) = ((ww as f32 - 2.0 * m).max(1.0), (body_h as f32 - 2.0 * m).max(1.0));
                    let ar = pres.cx / pres.cy;
                    let (mut sw, mut sh) = (aw, aw / ar);
                    if sh > ah {
                        sh = ah;
                        sw = sh * ar;
                    }
                    let _ = sh;
                    let pm = self.renderer.render(pres, self.idx, sw.round().max(1.0) as u32);
                    let ox = ((ww as f32 - pm.width() as f32) / 2.0).max(0.0) as u32;
                    let oy = ((body_h as f32 - pm.height() as f32) / 2.0).max(0.0) as u32;
                    blit_rgba(&mut body, ww, &pm, ox, oy);
                }
                self.cache = Some((self.idx, ww, wh, full, body));
            }
            if let Some((_, _, _, _, body)) = &self.cache {
                frame[(bar * ww) as usize..].copy_from_slice(body);
            }
        }

        if bar > 0 {
            if let Some(mut pm) = tiny_skia::Pixmap::new(ww, bar) {
                let page = (n_slides > 0).then_some((self.idx, n_slides));
                let update = match &*self.update.lock().unwrap() {
                    Update::Available(r) => Some(UpdateButton { label: r.label(), style: UpdateStyle::Primary }),
                    Update::Busy => Some(UpdateButton { label: "更新を準備中…".into(), style: UpdateStyle::Busy }),
                    Update::Failed(_) => Some(UpdateButton { label: "更新できませんでした".into(), style: UpdateStyle::Failed }),
                    Update::None | Update::Done => None,
                };
                hits.extend(chrome::toolbar(&mut self.renderer, &mut pm, s, lw, &name, page, update.as_ref(), self.hover));
                blit_rgba(&mut frame, ww, &pm, 0, 0);
            }
        }
        self.hits = hits;
        if let Ok(mut buf) = surface.buffer_mut() {
            buf.copy_from_slice(&frame);
            let _ = buf.present();
        }
    }
}

impl ApplicationHandler<()> for App {
    /// an update thread changed the state
    fn user_event(&mut self, el: &ActiveEventLoop, _: ()) {
        if matches!(*self.update.lock().unwrap(), Update::Done) {
            el.exit();
        } else {
            self.request_redraw();
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("pptview").with_inner_size(winit::dpi::LogicalSize::new(1280.0, 800.0));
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
            WindowEvent::Resized(size) => {
                self.size = Some(size);
                self.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => self.request_redraw(),
            WindowEvent::DroppedFile(p) => self.load(p),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let s = self.window.as_ref().map_or(1.0, |w| w.scale_factor()) as f32;
                self.cursor = (position.x as f32 / s, position.y as f32 / s);
                let h = self.hit_at(self.cursor.0, self.cursor.1);
                self.set_hover(h);
            }
            WindowEvent::CursorLeft { .. } => self.set_hover(None),
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
                let (x, y) = self.cursor;
                if button == MouseButton::Left {
                    if let Some(a) = self.hit_at(x, y) {
                        self.act(a);
                        return;
                    }
                }
                // clicks on the toolbar or the start / about screen do nothing else
                let on_bar = !self.fullscreen() && y < BAR_H;
                if on_bar || self.about || self.count() == 0 {
                    return;
                }
                match button {
                    MouseButton::Left => self.go(1),
                    MouseButton::Right => self.go(-1),
                    _ => {}
                }
            }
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
                Key::Character(ref c) if self.modifiers.control_key() && c.as_str().eq_ignore_ascii_case("o") => self.pick_file(),
                Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown | NamedKey::PageDown | NamedKey::Space | NamedKey::Enter) => self.go(1),
                Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp | NamedKey::PageUp | NamedKey::Backspace) => self.go(-1),
                Key::Named(NamedKey::Home) => self.goto(0),
                Key::Named(NamedKey::End) => self.goto(usize::MAX),
                Key::Named(NamedKey::F5 | NamedKey::F11) => self.toggle_fullscreen(),
                Key::Named(NamedKey::F1) => {
                    self.about = !self.about;
                    self.request_redraw();
                }
                Key::Named(NamedKey::Escape) if self.about => self.act(Action::Close),
                Key::Named(NamedKey::Escape) => {
                    if self.fullscreen() {
                        self.toggle_fullscreen();
                    } else {
                        el.exit();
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
    let event_loop = EventLoop::<()>::with_user_event().build().expect("event loop");
    let proxy = event_loop.create_proxy();
    let update = Arc::new(Mutex::new(Update::None));
    {
        let (shared, proxy) = (update.clone(), proxy.clone());
        pxd_update::check_in_background(chrome::version(), move |r| {
            *shared.lock().unwrap() = Update::Available(r);
            let _ = proxy.send_event(());
        });
    }
    let mut app = App {
        path: None,
        pres: None,
        error: None,
        renderer: Renderer::new(),
        idx: 0,
        window: None,
        surface: None,
        cache: None,
        about: false,
        hits: Vec::new(),
        hover: None,
        cursor: (0.0, 0.0),
        modifiers: ModifiersState::empty(),
        size: None,
        update,
        proxy,
    };
    if let Some(p) = path {
        app.load(p);
    }
    let _ = event_loop.run_app(&mut app);
}
