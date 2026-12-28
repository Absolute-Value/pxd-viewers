//! Window + event loop: winit for the window and input, egui-winit to turn input into
//! egui events, `soft` to draw egui's output on the CPU, softbuffer to show the pixels.
//! (The same window/presentation stack as pptview; no GPU or OpenGL is used.)

use crate::soft;
use egui::ViewportId;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

pub trait App {
    fn update(&mut self, ctx: &egui::Context);
}

pub struct Options {
    pub title: String,
    pub size: [f32; 2],
}

struct Gfx {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    state: egui_winit::State,
}

struct Runner<A: App> {
    app: A,
    ctx: egui::Context,
    opts: Options,
    gfx: Option<Gfx>,
    raster: soft::Renderer,
    repaint_at: Option<Instant>,
    /// the app asked to close (ViewportCommand::Close)
    exit: bool,
}

pub fn run<A: App>(opts: Options, ctx: egui::Context, app: A) -> Result<(), winit::error::EventLoopError> {
    let event_loop = EventLoop::new()?;
    let mut runner = Runner { app, ctx, opts, gfx: None, raster: soft::Renderer::default(), repaint_at: None, exit: false };
    event_loop.run_app(&mut runner)
}

impl<A: App> Runner<A> {
    fn paint(&mut self) {
        let Some(g) = self.gfx.as_mut() else { return };
        let raw = g.state.take_egui_input(&g.window);
        let app = &mut self.app;
        let out = self.ctx.run(raw, |ctx| app.update(ctx));
        g.state.handle_platform_output(&g.window, out.platform_output);
        self.raster.set_textures(&out.textures_delta);

        let size = g.window.inner_size();
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
            if g.surface.resize(w, h).is_ok() {
                if let Ok(mut buf) = g.surface.buffer_mut() {
                    let clear = self.ctx.style().visuals.panel_fill;
                    self.raster.render(&prims, out.pixels_per_point, &mut buf, w.get() as usize, h.get() as usize, clear);
                    let _ = buf.present();
                }
            }
        }
        self.raster.free_textures(&out.textures_delta);

        // the window commands the app sends
        if let Some(vo) = out.viewport_output.get(&ViewportId::ROOT) {
            for cmd in &vo.commands {
                match cmd {
                    egui::ViewportCommand::Title(t) => g.window.set_title(t),
                    egui::ViewportCommand::Close => self.exit = true,
                    _ => {}
                }
            }
        }
        let delay = out.viewport_output.get(&ViewportId::ROOT).map(|v| v.repaint_delay).unwrap_or(Duration::MAX);
        if delay.is_zero() {
            g.window.request_redraw();
        } else if delay < Duration::from_secs(3600) {
            let at = Instant::now() + delay;
            self.repaint_at = Some(self.repaint_at.map_or(at, |t| t.min(at)));
        }
    }
}

impl<A: App> ApplicationHandler for Runner<A> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.opts.title.clone())
            .with_inner_size(LogicalSize::new(self.opts.size[0], self.opts.size[1]));
        // the icon embedded in the exe by build.rs
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::IconExtWindows;
            attrs.with_window_icon(winit::window::Icon::from_resource(1, None).ok())
        };
        let window = Rc::new(el.create_window(attrs).expect("failed to create window"));
        let context = softbuffer::Context::new(window.clone()).expect("softbuffer context");
        let surface = softbuffer::Surface::new(&context, window.clone()).expect("softbuffer surface");
        let state = egui_winit::State::new(
            self.ctx.clone(),
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(8192),
        );
        window.request_redraw();
        self.gfx = Some(Gfx { window, surface, state });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::CloseRequested => {
                el.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.paint();
                return;
            }
            _ => {}
        }
        let Some(g) = self.gfx.as_mut() else { return };
        let resp = g.state.on_window_event(&g.window, &event);
        if resp.repaint || matches!(event, WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }) {
            g.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.exit {
            el.exit();
            return;
        }
        match self.repaint_at {
            Some(t) if Instant::now() >= t => {
                self.repaint_at = None;
                if let Some(g) = &self.gfx {
                    g.window.request_redraw();
                }
                el.set_control_flow(ControlFlow::Wait);
            }
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}
