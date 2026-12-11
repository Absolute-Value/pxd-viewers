#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! docx-viewer
//!
//!   docx-viewer [FILE.docx]                 open a window (drag & drop / Ctrl+O also work)
//!   docx-viewer --html OUT.html FILE.docx   convert only, no window

use std::path::Path;

fn load(path: &Path) -> Result<(String, String), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let html = docx_viewer::render_html(&bytes, &name)?;
    Ok((name, html))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|s| s.as_str()) == Some("--html") {
        let (Some(out), Some(input)) = (args.get(1), args.get(2)) else {
            eprintln!("usage: docx-viewer --html OUT.html IN.docx");
            std::process::exit(2);
        };
        match load(Path::new(input)) {
            Ok((_, html)) => std::fs::write(out, html).unwrap_or_else(|e| { eprintln!("{out}: {e}"); std::process::exit(1) }),
            Err(e) => { eprintln!("{e}"); std::process::exit(1) }
        }
        return;
    }
    if matches!(args.first().map(|s| s.as_str()), Some("-h") | Some("--help")) {
        println!("usage: docx-viewer [FILE.docx]\n       docx-viewer --html OUT.html FILE.docx");
        return;
    }
    #[cfg(feature = "gui")]
    gui::run(args.first().map(std::path::PathBuf::from));
    #[cfg(not(feature = "gui"))]
    {
        eprintln!("built without the `gui` feature; use --html OUT.html FILE.docx");
        std::process::exit(2);
    }
}

#[cfg(feature = "gui")]
mod gui {
    use std::path::PathBuf;

    use base64::Engine;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::WebViewBuilder;

    enum UserEvent {
        Show(String, String),
        OpenUrl(String),
    }

    fn render_bytes(bytes: &[u8], name: &str) -> (String, String) {
        match docx_viewer::render_html(bytes, name) {
            Ok(h) => (format!("{name} - docx-viewer"), h),
            Err(e) => ("docx-viewer".into(), docx_viewer::welcome_html(Some(&format!("{name}: {e}")))),
        }
    }

    fn render_path(p: &std::path::Path) -> (String, String) {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(p) {
            Ok(b) => render_bytes(&b, &name),
            Err(e) => ("docx-viewer".into(), docx_viewer::welcome_html(Some(&format!("{}: {e}", p.display())))),
        }
    }

    fn open_external(url: &str) {
        if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:")) { return; }
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(url).spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }

    pub fn run(file: Option<PathBuf>) {
        let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
        let (title, html) = match &file {
            Some(p) => render_path(p),
            None => ("docx-viewer".into(), docx_viewer::welcome_html(None)),
        };
        let builder = WindowBuilder::new()
            .with_title(&title)
            .with_inner_size(tao::dpi::LogicalSize::new(1000.0, 1100.0));
        // the icon embedded in the exe by build.rs
        #[cfg(windows)]
        let builder = {
            use tao::platform::windows::IconExtWindows;
            builder.with_window_icon(tao::window::Icon::from_resource(1, None).ok())
        };
        let window = builder
            .build(&event_loop)
            .expect("failed to create window");

        let proxy_ipc = event_loop.create_proxy();
        let proxy_drop = event_loop.create_proxy();
        // WebView2 keeps its profile next to the exe by default, which is not writable
        // when installed under Program Files. Keep it in %LOCALAPPDATA% instead.
        #[cfg(target_os = "windows")]
        let mut web_context = wry::WebContext::new(
            std::env::var_os("LOCALAPPDATA")
                .map(|d| PathBuf::from(d).join("docx-viewer").join("WebView2")),
        );
        #[cfg(target_os = "windows")]
        let builder = WebViewBuilder::new_with_web_context(&mut web_context);
        #[cfg(not(target_os = "windows"))]
        let builder = WebViewBuilder::new();
        let builder = builder
            .with_html(html)
            .with_devtools(cfg!(debug_assertions))
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                let body = req.body();
                if let Some(rest) = body.strip_prefix("load:") {
                    let Some((name, b64)) = rest.split_once(':') else { return };
                    let name = percent_decode(name);
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                        let (t, h) = render_bytes(&bytes, &name);
                        let _ = proxy_ipc.send_event(UserEvent::Show(t, h));
                    }
                } else if let Some(url) = body.strip_prefix("open:") {
                    let _ = proxy_ipc.send_event(UserEvent::OpenUrl(url.to_string()));
                }
            })
            .with_drag_drop_handler(move |e| {
                if let wry::DragDropEvent::Drop { paths, .. } = e {
                    if let Some(p) = paths.first() {
                        let (t, h) = render_path(p);
                        let _ = proxy_drop.send_event(UserEvent::Show(t, h));
                    }
                    return true;
                }
                false
            });

        #[cfg(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android"))]
        let webview = builder.build(&window).expect("failed to create webview");
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android")))]
        let webview = {
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewBuilderExtUnix;
            builder.build_gtk(window.default_vbox().expect("gtk vbox")).expect("failed to create webview")
        };

        event_loop.run(move |event, _, control_flow| {
            *control_flow = ControlFlow::Wait;
            match event {
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
                Event::UserEvent(UserEvent::Show(title, html)) => {
                    window.set_title(&title);
                    let _ = webview.load_html(&html);
                }
                Event::UserEvent(UserEvent::OpenUrl(u)) => open_external(&u),
                _ => {}
            }
        });
    }

    fn percent_decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' && i + 2 < b.len() + 0 && i + 2 <= b.len() - 1 {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(v); i += 3; continue; }
            }
            out.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}
