#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod chart;
mod chrome;
mod color;
mod geom;
mod pkg;
mod render;
mod text;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut file = None;
    let mut png_dir = None;
    let mut width = 1920u32;
    let mut only: Option<usize> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--png" => {
                png_dir = args.get(i + 1).cloned();
                i += 1;
            }
            "--width" => {
                width = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(width);
                i += 1;
            }
            "--slide" => {
                only = args.get(i + 1).and_then(|v| v.parse::<usize>().ok()).map(|v| v.saturating_sub(1));
                i += 1;
            }
            "-h" | "--help" => {
                println!("pptview <file.pptx>                       open viewer window");
                println!("pptview <file.pptx> --png DIR [--width N] [--slide K]   render slides to PNG");
                return;
            }
            a => file = Some(PathBuf::from(a)),
        }
        i += 1;
    }

    if let Some(dir) = png_dir {
        let Some(file) = file else {
            eprintln!("no input file");
            std::process::exit(2);
        };
        let pres = match render::Presentation::open(&file) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        std::fs::create_dir_all(&dir).ok();
        let mut r = render::Renderer::new();
        for idx in 0..pres.slides.len() {
            if only.is_some_and(|o| o != idx) {
                continue;
            }
            let t = std::time::Instant::now();
            let pm = r.render(&pres, idx, width);
            let out = PathBuf::from(&dir).join(format!("slide{:03}.png", idx + 1));
            if let Err(e) = pm.save_png(&out) {
                eprintln!("{}: {e}", out.display());
            } else {
                println!("{} ({} ms)", out.display(), t.elapsed().as_millis());
            }
        }
        return;
    }
    app::run(file);
}
