//! EMF / WMF (and TIFF) decoding.
//!
//! On Windows these are rendered with GDI+, which is what Office itself uses
//! for legacy metafiles, so the result matches Excel. Elsewhere they are
//! not decoded and the caller shows a placeholder.

use eframe::egui::ColorImage;

/// Rough check for formats that only the platform decoder handles.
pub fn is_platform_format(bytes: &[u8]) -> bool {
    let emf = bytes.len() >= 44 && bytes[0..4] == [1, 0, 0, 0] && &bytes[40..44] == b" EMF";
    let wmf_placeable = bytes.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]);
    let wmf = bytes.len() >= 4 && (bytes[0..2] == [1, 0] || bytes[0..2] == [2, 0]) && bytes[2..4] == [9, 0];
    let tiff = bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*");
    emf || wmf_placeable || wmf || tiff
}

#[cfg(not(windows))]
pub fn decode(_bytes: &[u8]) -> Option<ColorImage> {
    None
}

#[cfg(windows)]
pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    win::decode(bytes)
}

#[cfg(windows)]
mod win {
    use super::ColorImage;
    use core::ffi::c_void;
    use std::sync::OnceLock;
    use windows_sys::Win32::Graphics::GdiPlus::*;
    use windows_sys::Win32::UI::Shell::SHCreateMemStream;

    const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;
    const MAX_SIDE: f32 = 2048.0;
    const MIN_SIDE: f32 = 512.0;

    fn startup() -> bool {
        static TOKEN: OnceLock<Option<usize>> = OnceLock::new();
        TOKEN
            .get_or_init(|| unsafe {
                let input = GdiplusStartupInput {
                    GdiplusVersion: 1,
                    DebugEventCallback: 0,
                    SuppressBackgroundThread: 0,
                    SuppressExternalCodecs: 0,
                };
                let mut token = 0usize;
                let ok = GdiplusStartup(&mut token, &input, std::ptr::null_mut()) == Ok;
                ok.then_some(token)
            })
            .is_some()
    }

    /// Calls IUnknown::Release on a COM object (windows-sys has no vtables).
    unsafe fn release(obj: *mut c_void) {
        unsafe {
            let vtbl = *(obj as *const *const usize);
            let f: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
            f(obj);
        }
    }

    /// Renders `img` into a w×h BGRA buffer over a solid background.
    unsafe fn render(img: *mut GpImage, w: i32, h: i32, bg: u32) -> Option<Vec<u8>> {
        unsafe {
            let mut buf = vec![0u8; (w * h * 4) as usize];
            let mut bmp: *mut GpBitmap = std::ptr::null_mut();
            if GdipCreateBitmapFromScan0(w, h, w * 4, PIXEL_FORMAT_32BPP_ARGB, buf.as_mut_ptr(), &mut bmp) != Ok {
                return None;
            }
            let mut g: *mut GpGraphics = std::ptr::null_mut();
            let mut ok = GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g) == Ok;
            if ok {
                GdipGraphicsClear(g, bg);
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
                GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
                ok = GdipDrawImageRectI(g, img, 0, 0, w, h) == Ok;
                GdipDeleteGraphics(g);
            }
            GdipDisposeImage(bmp as *mut GpImage);
            ok.then_some(buf)
        }
    }

    pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
        if !startup() || bytes.len() > u32::MAX as usize {
            return None;
        }
        unsafe {
            let stream = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
            if stream.is_null() {
                return None;
            }
            let mut img: *mut GpImage = std::ptr::null_mut();
            let st = GdipLoadImageFromStream(stream, &mut img);
            let out = if st == Ok && !img.is_null() {
                let r = decode_image(img);
                GdipDisposeImage(img);
                r
            } else {
                None
            };
            release(stream);
            out
        }
    }

    unsafe fn decode_image(img: *mut GpImage) -> Option<ColorImage> {
        unsafe {
            let mut rect = RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
            let mut unit: Unit = 0;
            GdipGetImageBounds(img, &mut rect, &mut unit);
            let (mut w, mut h) = (rect.Width.abs(), rect.Height.abs());
            if !(w >= 1.0 && h >= 1.0) {
                let (mut iw, mut ih) = (0u32, 0u32);
                GdipGetImageWidth(img, &mut iw);
                GdipGetImageHeight(img, &mut ih);
                w = iw as f32;
                h = ih as f32;
            }
            if !(w >= 1.0 && h >= 1.0) {
                return None;
            }
            // Render metafiles at a resolution that stays sharp when zoomed.
            let long = w.max(h);
            let scale = (long * 2.0).clamp(MIN_SIDE, MAX_SIDE) / long;
            let (pw, ph) = (((w * scale).round() as i32).max(1), ((h * scale).round() as i32).max(1));

            // GDI records do not write alpha, so render over white and black and
            // recover coverage from the difference.
            let white = render(img, pw, ph, 0xFFFF_FFFF)?;
            let black = render(img, pw, ph, 0xFF00_0000)?;
            let mut rgba = vec![0u8; white.len()];
            for ((o, wp), bp) in rgba.chunks_exact_mut(4).zip(white.chunks_exact(4)).zip(black.chunks_exact(4)) {
                // BGRA order in both buffers.
                let d = (0..3).map(|i| wp[i] as i32 - bp[i] as i32).max().unwrap_or(0).clamp(0, 255);
                let a = 255 - d;
                if a > 0 {
                    // black-background pixel = colour * alpha (premultiplied)
                    for (c, i) in [(0usize, 2usize), (1, 1), (2, 0)] {
                        o[c] = ((bp[i] as i32 * 255 + a / 2) / a).min(255) as u8;
                    }
                }
                o[3] = a as u8;
            }
            Some(ColorImage::from_rgba_unmultiplied([pw as usize, ph as usize], &rgba))
        }
    }
}
