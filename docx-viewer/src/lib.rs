//! docx-viewer core: turns a .docx into a self-contained HTML page that the
//! embedded script paginates exactly like Word's print layout.

mod package;
mod props;
mod render;
mod styles;
mod theme;
mod util;

pub use util::esc;

const CSS: &str = include_str!("assets/viewer.css");
const JS: &str = include_str!("assets/viewer.js");

fn toolbar(name: &str) -> String {
    format!(
        "<div id=\"toolbar\"><button id=\"b-open\" title=\"開く (Ctrl+O)\">開く</button>\
<span class=\"name\">{}</span><span class=\"sp\"></span><span class=\"info\" id=\"info\"></span>\
<button id=\"b-zout\" title=\"縮小 (Ctrl+-)\">−</button><span class=\"info\" id=\"zoom\">100%</span>\
<button id=\"b-zin\" title=\"拡大 (Ctrl++)\">＋</button><button id=\"b-100\">100%</button>\
<button id=\"b-fit\">幅に合わせる</button><button id=\"b-print\" title=\"印刷 / PDF (Ctrl+P)\">印刷</button>\
<a class=\"hl credit\" href=\"{URL}\" title=\"PXD Viewers {ver}&#10;{URL}&#10;License: CC BY-ND 4.0\">© {AUTHOR}</a></div>",
        esc(name),
        ver = version()
    )
}

/// Render a .docx file (raw bytes) into a complete HTML document.
pub fn render_html(docx: &[u8], name: &str) -> Result<String, String> {
    // A malformed file must never take the whole application down.
    let body = std::panic::catch_unwind(|| -> Result<String, String> {
        let pkg = package::Package::open(docx)?;
        let mut r = render::Renderer::new(&pkg);
        r.render()
    })
    .map_err(|e| {
        let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        format!("この文書の読み込み中に内部エラーが発生しました: {msg}")
    })??;
    Ok(format!(
        "<!DOCTYPE html><html lang=\"ja\"><head><meta charset=\"utf-8\"><title>{title}</title><style>{CSS}</style></head><body>{tb}\
<div id=\"viewport\"><div id=\"pages\"></div></div><div id=\"loading\">レイアウト中…</div><div id=\"src\">{body}</div><script>{JS}</script></body></html>",
        title = esc(name),
        tb = toolbar(name),
    ))
}

pub const AUTHOR: &str = "Absolute-Value";
pub const URL: &str = "https://github.com/Absolute-Value/pxd-viewers";

/// Version shown to users: the release version when built by CI, else the crate version.
pub fn version() -> &'static str {
    option_env!("PXD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Start screen shown when no file was given.
pub fn welcome_html(message: Option<&str>) -> String {
    let msg = message.map(|m| format!("<p class=\"err\">{}</p>", esc(m))).unwrap_or_default();
    format!(
        "<!DOCTYPE html><html lang=\"ja\"><head><meta charset=\"utf-8\"><title>DOCX Viewer</title><style>{CSS}</style></head><body>{tb}\
<div id=\"viewport\"><div id=\"pages\"></div></div><div class=\"welcome\"><div class=\"drop\"><b>docx-viewer {ver}</b>\
.docx ファイルをここにドロップ<br>または「開く」(Ctrl+O)を押してください{msg}\
<div class=\"about\">PXD Viewers &nbsp;©&nbsp; {AUTHOR}<br><a class=\"hl\" href=\"{URL}\">{URL}</a><br><small>License: CC BY-ND 4.0</small></div>\
</div></div><script>{JS}</script></body></html>",
        tb = toolbar(""),
        ver = version()
    )
}
