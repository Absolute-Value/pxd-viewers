#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chart;
mod csv;
mod fonts;
mod metafile;
mod numfmt;
mod shape;
mod soft;
mod window;
mod xlsx;
mod xml;

use egui::{
    self, emath::Rot2, text::LayoutJob, Align, Color32, FontFamily, FontId, Galley, Pos2, Rect,
    Sense, Shape, Stroke, TextFormat, Vec2,
};
use numfmt::{Formatted, Piece};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use xlsx::{Range, Sheet, Value, Workbook};

const GRID: Color32 = Color32::from_rgb(212, 212, 212);
const HDR_BG: Color32 = Color32::from_rgb(245, 245, 245);
const HDR_LINE: Color32 = Color32::from_rgb(200, 200, 200);
const HDR_SEL: Color32 = Color32::from_rgb(210, 210, 210);
// docs/design.md
const PAPER: Color32 = Color32::WHITE;
const INK: Color32 = Color32::from_rgb(0x22, 0x30, 0x3C);
const MUTED: Color32 = Color32::from_rgb(0x5B, 0x68, 0x73);
const RULE: Color32 = Color32::from_rgb(0xC3, 0xCB, 0xD2);
const HOVER: Color32 = Color32::from_rgb(0xEE, 0xF1, 0xF3);
const PRESSED: Color32 = Color32::from_rgb(0xE2, 0xE7, 0xEB);
const ACCENT: Color32 = Color32::from_rgb(0x2E, 0x8B, 0x6E);
const ACCENT_LIGHT: Color32 = Color32::from_rgb(0xD8, 0xEC, 0xE5);
const ERROR: Color32 = Color32::from_rgb(0xA3, 0x3A, 0x2B);
const SEL: Color32 = ACCENT;
const EXTRA_ROWS: u32 = 300;
const AUTHOR: &str = "Absolute-Value";
const URL: &str = "https://github.com/Absolute-Value/pxd-viewers";

/// State of the update button in the toolbar (shared with the update threads).
enum Update {
    None,
    Available(pxd_update::Release),
    Busy,
    Failed(String),
    /// the installer is running: close
    Done,
}

/// Bold UI typeface (BIZ UDPGothic Bold when installed).
fn bold() -> FontFamily {
    FontFamily::Name(fonts::UI_BOLD.into())
}

/// Colours, shapes and type sizes from docs/design.md.
fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.override_text_color = Some(INK);
    v.panel_fill = PAPER;
    v.window_fill = PAPER;
    v.extreme_bg_color = PAPER;
    v.faint_bg_color = HOVER;
    v.hyperlink_color = MUTED;
    v.selection.bg_fill = ACCENT_LIGHT;
    v.selection.stroke = Stroke::new(1.0, INK);
    for (w, fill) in [
        (&mut v.widgets.inactive, PAPER),
        (&mut v.widgets.hovered, HOVER),
        (&mut v.widgets.active, PRESSED),
        (&mut v.widgets.open, HOVER),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, RULE);
        w.fg_stroke = Stroke::new(1.0, INK);
        w.corner_radius = egui::CornerRadius::same(4);
        w.expansion = 0.0;
    }
    // keyboard focus: accent ring
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, RULE);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, RULE); // panel borders, separators
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    v.widgets.noninteractive.bg_fill = PAPER;
    v.widgets.noninteractive.weak_bg_fill = PAPER;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        use egui::TextStyle;
        s.text_styles.insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(13.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Heading, FontId::new(22.0, bold()));
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.visuals.selection.stroke = Stroke::new(2.0, ACCENT);
    });
}

/// Version shown to users: the release version when built by CI, else the crate version.
fn version() -> &'static str {
    option_env!("PXD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}
const EXTRA_COLS: u32 = 40;

fn main() {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let ctx = egui::Context::default();
    let mut app = App::new();
    app.fonts.apply(&ctx);
    apply_theme(&ctx);
    {
        let (state, ctx) = (app.update.clone(), ctx.clone());
        pxd_update::check_in_background(version(), move |r| {
            *state.lock().unwrap() = Update::Available(r);
            ctx.request_repaint();
        });
    }
    if let Some(p) = path {
        app.open(p);
    }
    let opts = window::Options { title: "xlsx viewer".into(), size: [1200.0, 800.0] };
    if let Err(e) = window::run(opts, ctx, app) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// Pixel geometry of a sheet at 100% zoom.
struct Geo {
    col_x: Vec<f32>, // prefix sums, len = ncols + 1
    row_y: Vec<f32>,
    mdw: f32,
}

impl Geo {
    fn ncols(&self) -> u32 {
        self.col_x.len() as u32 - 1
    }
    fn nrows(&self) -> u32 {
        self.row_y.len() as u32 - 1
    }
}

fn col_px(width: f64, mdw: f32) -> f32 {
    let mdw = mdw as f64;
    (((256.0 * width + (128.0 / mdw).trunc()) / 256.0) * mdw).trunc() as f32
}

fn build_geo(wb: &Workbook, sh: &Sheet) -> Geo {
    let f0 = wb.font(wb.xf(0).font);
    let (mdw, def_row_pt) = fonts::metrics_for(&f0.name, f0.size);
    let def_col_px = match (sh.default_col_width, sh.base_col_width) {
        (Some(w), _) => col_px(w, mdw),
        (None, b) => {
            let base = b.unwrap_or(8.0) as f32;
            ((base * mdw + 5.0) / 8.0).ceil() * 8.0
        }
    };
    // make room for charts that extend past the used range
    let (mut max_col, mut max_row) = (sh.max_col, sh.max_row);
    for a in sh
        .charts
        .iter()
        .map(|c| &c.anchor)
        .chain(sh.pictures.iter().map(|p| &p.anchor))
        .chain(sh.shapes.iter().map(|s| &s.anchor))
    {
        if let chart::Anchor::TwoCell(_, to) | chart::Anchor::OneCell(to, _) = a {
            max_col = max_col.max(to.0 + 2);
            max_row = max_row.max(to.2 + 20);
        }
    }
    let ncols = (max_col + 1 + EXTRA_COLS).min(16384);
    let mut col_x = Vec::with_capacity(ncols as usize + 1);
    col_x.push(0.0);
    let mut acc = 0.0;
    for c in 0..ncols {
        let w = match sh.col_info(c) {
            Some(ci) if ci.hidden => 0.0,
            Some(ci) => ci.width.map(|w| col_px(w, mdw)).unwrap_or(def_col_px),
            None => def_col_px,
        };
        acc += w;
        col_x.push(acc);
    }
    let def_row_pt = sh.default_row_height.unwrap_or(def_row_pt);
    let nrows = (max_row + 1 + EXTRA_ROWS).min(1_048_576);
    let mut row_y = Vec::with_capacity(nrows as usize + 1);
    row_y.push(0.0);
    let mut acc = 0.0f32;
    for r in 0..nrows {
        let h_pt = match sh.rows.get(&r) {
            Some(ri) if ri.hidden => 0.0,
            Some(ri) => ri.height.unwrap_or_else(|| {
                // auto height from the largest font in the row
                let mut h = def_row_pt;
                for c in &ri.cells {
                    if matches!(c.value, Value::Empty) {
                        continue;
                    }
                    let f = wb.font(wb.xf(c.style).font);
                    let (_, rh) = fonts::metrics_for(&f.name, f.size);
                    h = h.max(rh);
                }
                h
            }),
            None => def_row_pt,
        };
        acc += (h_pt * 96.0 / 72.0).round();
        row_y.push(acc);
    }
    Geo { col_x, row_y, mdw }
}

/// Index of the first boundary item i with v[i+1] > x.
fn find_index(v: &[f32], x: f32) -> u32 {
    let i = v.partition_point(|&p| p <= x);
    (i.saturating_sub(1)) as u32
}

struct App {
    wb: Option<Workbook>,
    path: Option<PathBuf>,
    error: Option<String>,
    sheet: usize,
    geos: HashMap<usize, Geo>,
    fonts: fonts::FontLib,
    user_zoom: f32,
    sel: (u32, u32),
    scroll_to: Option<Vec2>,
    textures: HashMap<String, egui::TextureHandle>,
    /// last title sent to the window
    title: String,
    update: Arc<std::sync::Mutex<Update>>,
}

struct TextDraw {
    items: Vec<(Pos2, Arc<Galley>, f32)>,
    clip: Rect,
    fake_bold: bool,
}

/// One pane of the (possibly frozen) sheet view.
#[derive(Clone, Copy)]
struct Pane {
    clip: Rect,
    x0: f32, // screen x of col boundary 0 minus scroll
    y0: f32,
    rows: (u32, u32), // [a, b)
    cols: (u32, u32),
}

impl App {
    fn new() -> Self {
        App {
            wb: None,
            path: None,
            error: None,
            sheet: 0,
            geos: HashMap::new(),
            fonts: fonts::FontLib::new(),
            user_zoom: 1.0,
            sel: (0, 0),
            scroll_to: None,
            textures: HashMap::new(),
            title: String::new(),
            update: Arc::new(std::sync::Mutex::new(Update::None)),
        }
    }

    fn open(&mut self, p: PathBuf) {
        let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let opened = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|bytes| {
            if matches!(ext.as_str(), "csv" | "tsv" | "tab" | "txt") {
                Workbook::from_csv(&bytes, &name)
            } else {
                Workbook::open(bytes)
            }
        });
        match opened {
            Ok(wb) => {
                for f in &wb.styles.fonts {
                    self.fonts.ensure(&f.name);
                }
                let minor = if wb.theme.minor_font.is_empty() { "Calibri".to_string() } else { wb.theme.minor_font.clone() };
                self.fonts.ensure(&minor);
                self.sheet = wb.active_tab;
                self.wb = Some(wb);
                self.textures.clear();
                self.error = None;
                self.geos.clear();
                self.sel = (0, 0);
                self.user_zoom = 1.0;
                self.scroll_to = Some(Vec2::ZERO);
            }
            Err(e) => self.error = Some(e),
        }
        self.path = Some(p);
    }

    fn ensure_sheet(&mut self) {
        let Some(wb) = self.wb.as_mut() else { return };
        let i = self.sheet;
        if !self.geos.contains_key(&i) {
            wb.sheet(i);
            // fonts used in rich text runs
            let sh = wb.loaded[i].as_ref().unwrap();
            let mut names = HashSet::new();
            for row in sh.rows.values() {
                for c in &row.cells {
                    if let Value::Rich(runs) = &c.value {
                        for r in runs.iter() {
                            if let Some(f) = &r.font {
                                names.insert(f.name.clone());
                            }
                        }
                    }
                }
            }
            for so in &sh.shapes {
                for leaf in &so.leaves {
                    for pa in &leaf.paras {
                        for r in &pa.runs {
                            if let Some(f) = &r.font {
                                if !f.starts_with('+') {
                                    names.insert(f.clone());
                                }
                            }
                        }
                    }
                }
            }
            for f in [&wb.theme.major_font, &wb.theme.minor_font_jpan, &wb.theme.major_font_jpan] {
                if !f.is_empty() {
                    names.insert(f.clone());
                }
            }
            for n in names {
                self.fonts.ensure(&n);
            }
            let geo = build_geo(wb, sh);
            self.geos.insert(i, geo);
        }
    }
}

impl window::App for App {
    fn update(&mut self, ctx: &egui::Context) {
        // file drop
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(p) = dropped.into_iter().next() {
            self.open(p);
        }
        // zoom keys
        let (zoom_delta, ctrl) = ctx.input(|i| (i.zoom_delta(), i.modifiers.command));
        if zoom_delta != 1.0 && ctrl {
            self.user_zoom = (self.user_zoom * zoom_delta).clamp(0.1, 4.0);
        }
        self.ensure_sheet();
        if self.fonts.dirty {
            // new fonts become usable on the next frame
            self.fonts.apply(ctx);
            ctx.request_repaint();
            return;
        }

        // window title: "file - xlsx-viewer"
        let title = match &self.path {
            Some(p) => format!("{} - xlsx-viewer", p.file_name().map(|s| s.to_string_lossy()).unwrap_or_default()),
            None => "xlsx-viewer".into(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if matches!(*self.update.lock().unwrap(), Update::Done) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
            self.pick_file();
        }

        egui::TopBottomPanel::top("top")
            .exact_height(36.0)
            .frame(egui::Frame::NONE.fill(PAPER).inner_margin(egui::Margin { left: 0, right: 10, top: 0, bottom: 0 }))
            .show(ctx, |ui| self.top_bar(ui));
        if self.wb.is_some() {
            egui::TopBottomPanel::top("formula")
                .exact_height(28.0)
                .frame(egui::Frame::NONE.fill(PAPER).inner_margin(egui::Margin::symmetric(10, 0)))
                .show(ctx, |ui| self.formula_bar(ui));
            egui::TopBottomPanel::bottom("tabs")
                .exact_height(30.0)
                .frame(egui::Frame::NONE.fill(PAPER).inner_margin(egui::Margin::symmetric(8, 0)))
                .show(ctx, |ui| self.tabs(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(PAPER)).show(ctx, |ui| {
            if self.wb.is_none() {
                self.empty_state(ui);
            } else {
                self.grid(ui);
            }
            // a file is being dragged over the window
            if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
                ui.painter().rect_stroke(ui.max_rect().shrink(1.5), 0.0, Stroke::new(3.0, ACCENT), egui::StrokeKind::Inside);
            }
        });
    }
}

impl App {
    fn pick_file(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Excel・CSV", &["xlsx", "xlsm", "xltx", "xltm", "csv", "tsv", "txt"])
            .add_filter("Excel", &["xlsx", "xlsm", "xltx", "xltm"])
            .add_filter("CSV・TSV", &["csv", "tsv", "txt"])
            .pick_file() {
            self.open(p);
        }
    }

    /// Toolbar (docs/design.md): [strip X] file name ... － 100% ＋ | 100% | ファイルを開く | © author
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let r = ui.max_rect();
        ui.painter().rect_filled(Rect::from_min_size(r.min, egui::vec2(4.0, r.height())), 0.0, ACCENT);
        // narrow windows: hide the least needed parts first (docs/design.md)
        let w = r.width() + 10.0; // the panel has a 10 px right margin
        let (show_credit, show_100, show_zoom) = (w >= 900.0, w >= 780.0, w >= 560.0);
        // the right side is laid out first, so the file name gets what is left and is shortened with "…"
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if show_credit {
                ui.hyperlink_to(egui::RichText::new(format!("© {AUTHOR}")).size(12.0).color(MUTED), URL)
                    .on_hover_text(format!("PXD Viewers {}\n{URL}\nライセンス: CC BY-ND 4.0", version()));
            }
            if ui.button("ファイルを開く").on_hover_text("ファイルを開く (Ctrl+O)").clicked() {
                self.pick_file();
            }
            self.update_button(ui);
            if let Some(wb) = &self.wb {
                let sz = wb.loaded.get(self.sheet).and_then(|s| s.as_ref()).map(|s| s.zoom).unwrap_or(1.0);
                let pct = (sz * self.user_zoom * 100.0).round();
                if show_100 && ui.button("100%").on_hover_text("100% で表示").clicked() {
                    self.user_zoom = 1.0 / sz;
                }
                if show_zoom {
                    ui.add_space(4.0);
                    if ui.button("＋").on_hover_text("拡大 (Ctrl+ホイール)").clicked() {
                        self.user_zoom = (self.user_zoom * 1.1).min(4.0);
                    }
                    ui.add_sized([44.0, 20.0], egui::Label::new(egui::RichText::new(format!("{pct}%")).color(MUTED)));
                    if ui.button("－").on_hover_text("縮小 (Ctrl+ホイール)").clicked() {
                        self.user_zoom = (self.user_zoom / 1.1).max(0.1);
                    }
                }
            }
            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("X").size(15.0).color(ACCENT).family(bold()));
                ui.add_space(4.0);
                if let Some(p) = &self.path {
                    let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    ui.add(egui::Label::new(egui::RichText::new(name).family(bold())).truncate());
                }
            });
        });
    }

    /// "v1.2.3 に更新" when a newer release exists (never hidden in narrow windows).
    fn update_button(&mut self, ui: &mut egui::Ui) {
        let mut state = self.update.lock().unwrap();
        let (label, hint, primary, enabled) = match &*state {
            Update::None | Update::Done => return,
            Update::Available(r) => (r.label(), r.hint().to_string(), true, true),
            Update::Busy => ("更新を準備中…".to_string(), String::new(), true, false),
            Update::Failed(e) => ("更新できませんでした".to_string(), format!("{e}\n押すとリリースのページを開きます。"), false, true),
        };
        let text = if primary {
            egui::RichText::new(label).color(Color32::WHITE).family(bold())
        } else {
            egui::RichText::new(label).color(ERROR)
        };
        let mut b = egui::Button::new(text);
        if primary {
            b = b.fill(ACCENT).stroke(Stroke::new(1.0, ACCENT));
        }
        let mut resp = ui.add_enabled(enabled, b);
        if !hint.is_empty() {
            resp = resp.on_hover_text(hint);
        }
        if !resp.clicked() {
            return;
        }
        match std::mem::replace(&mut *state, Update::Busy) {
            Update::Available(r) => {
                let (shared, ctx) = (self.update.clone(), ui.ctx().clone());
                pxd_update::install_in_background(r, "xlsx-viewer.exe", self.path.clone(), move |res| {
                    *shared.lock().unwrap() = match res {
                        Ok(()) => Update::Done,
                        Err(e) => Update::Failed(e),
                    };
                    ctx.request_repaint();
                });
            }
            Update::Failed(e) => {
                pxd_update::open_release_page();
                *state = Update::Failed(e);
            }
            other => *state = other,
        }
    }

    /// Cell address and the selected cell's value or formula.
    fn formula_bar(&mut self, ui: &mut egui::Ui) {
        let Some(sh) = self.wb.as_ref().and_then(|wb| wb.loaded.get(self.sheet)).and_then(|s| s.as_ref()) else { return };
        ui.horizontal_centered(|ui| {
            let (r, c) = self.sel;
            ui.add_sized([56.0, 20.0], egui::Label::new(egui::RichText::new(format!("{}{}", xlsx::col_name(c), r + 1)).color(MUTED)));
            ui.separator();
            let content = match sh.cell(r, c) {
                Some(cell) => match (&cell.formula, &cell.value) {
                    (Some(f), _) => format!("={f}"),
                    (None, Value::Number(n)) => numfmt::general(*n, 17),
                    (None, Value::Str(s)) => s.clone(),
                    (None, Value::Rich(r)) => r.iter().map(|x| x.text.as_str()).collect(),
                    (None, Value::Bool(b)) => if *b { "TRUE".into() } else { "FALSE".into() },
                    (None, Value::Error(e)) => e.clone(),
                    (None, Value::Empty) => String::new(),
                },
                None => String::new(),
            };
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if sh.has_drawings {
                    ui.label(egui::RichText::new("SmartArt・OLE などのオブジェクトは表示していません").size(12.0).color(MUTED));
                }
                let mut s = content;
                ui.add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY).frame(false));
            });
        });
    }

    /// No file: what to do next, the open button, and the credit.
    fn empty_state(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 2.0 - 160.0).max(16.0));
            let (rect, _) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), Sense::hover());
            ui.painter().rect_filled(rect, 12.0, ACCENT);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "X", FontId::new(34.0, bold()), Color32::WHITE);
            ui.add_space(18.0);
            let mut job = LayoutJob::default();
            job.append("xlsx-viewer ", 0.0, TextFormat { font_id: FontId::new(22.0, bold()), color: INK, ..Default::default() });
            job.append(version(), 0.0, TextFormat { font_id: FontId::new(13.0, FontFamily::Proportional), color: MUTED, valign: Align::BOTTOM, ..Default::default() });
            ui.label(job);
            ui.add_space(8.0);
            ui.label(egui::RichText::new(".xlsx・.csv ファイルをここにドロップするか、「ファイルを開く」を押してください。").size(14.0));
            if let Some(e) = &self.error {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(format!("開けませんでした: {e}")).size(14.0).color(ERROR));
            }
            ui.add_space(20.0);
            let open = egui::Button::new(egui::RichText::new("ファイルを開く").color(Color32::WHITE).family(bold()))
                .fill(ACCENT)
                .stroke(Stroke::NONE)
                .min_size(egui::vec2(0.0, 34.0));
            ui.spacing_mut().button_padding.x = 18.0;
            if ui.add(open).on_hover_text("ファイルを開く (Ctrl+O)").clicked() {
                self.pick_file();
            }
            ui.add_space(40.0);
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.label(egui::RichText::new(format!("PXD Viewers © {AUTHOR}")).size(12.0).color(MUTED));
            ui.hyperlink_to(egui::RichText::new(URL).size(12.0).color(MUTED).underline(), URL);
            ui.label(egui::RichText::new("ライセンス: CC BY-ND 4.0").size(12.0).color(MUTED));
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let Some(wb) = &self.wb else { return };
        let mut clicked = None;
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, s) in wb.sheets.iter().enumerate() {
                    if s.hidden {
                        continue;
                    }
                    let sel = i == self.sheet;
                    let mut text = egui::RichText::new(&s.name);
                    if sel {
                        text = text.family(bold());
                    }
                    let resp = ui.selectable_label(sel, text);
                    if let Some(tc) = wb.loaded.get(i).and_then(|s| s.as_ref()).and_then(|s| s.tab_color.clone()) {
                        if let Some(c) = wb.color(&tc) {
                            let r = resp.rect;
                            ui.painter().rect_filled(
                                Rect::from_min_max(Pos2::new(r.min.x, r.max.y - 3.0), r.max),
                                0.0,
                                c,
                            );
                        }
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
            });
        });
        if let Some(i) = clicked {
            if i != self.sheet {
                self.sheet = i;
                self.sel = (0, 0);
                self.user_zoom = 1.0;
                self.scroll_to = Some(Vec2::ZERO);
            }
        }
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let sheet_idx = self.sheet;
        // upload pictures of this sheet as GPU textures (once)
        if let Some(sh) = self.wb.as_ref().and_then(|w| w.loaded[sheet_idx].as_ref()) {
            for pc in &sh.pictures {
                if let (Some(img), false) = (&pc.image, self.textures.contains_key(&pc.key)) {
                    let t = ui.ctx().load_texture(pc.key.clone(), (**img).clone(), egui::TextureOptions::LINEAR);
                    self.textures.insert(pc.key.clone(), t);
                }
            }
        }
        let tex_ids: HashMap<String, egui::TextureId> = self.textures.iter().map(|(k, v)| (k.clone(), v.id())).collect();
        let wb = self.wb.as_ref().unwrap();
        let Some(sh) = wb.loaded[sheet_idx].as_ref() else { return };
        let geo = &self.geos[&sheet_idx];
        let z = sh.zoom * self.user_zoom;
        let hdr_h = (20.0 * z).round();
        let max_row_label = geo.nrows();
        let digits = max_row_label.to_string().len().max(2) as f32;
        let hdr_w = ((digits * 7.0 + 12.0) * z).round().max(26.0 * z);
        let fr = sh.freeze_rows.min(geo.nrows());
        let fc = sh.freeze_cols.min(geo.ncols());
        let frozen_w = geo.col_x[fc as usize] * z;
        let frozen_h = geo.row_y[fr as usize] * z;
        let total = Vec2::new(
            hdr_w + geo.col_x[geo.ncols() as usize] * z + 50.0,
            hdr_h + geo.row_y[geo.nrows() as usize] * z + 50.0,
        );

        let mut sa = egui::ScrollArea::both().auto_shrink([false, false]);
        if let Some(off) = self.scroll_to.take() {
            sa = sa.scroll_offset(off);
        }
        let mut new_sel = None;
        let egui_ctx = ui.ctx().clone();
        sa.show_viewport(ui, |ui, viewport| {
            ui.set_min_size(total);
            let view = ui.clip_rect();
            let resp = ui.interact(view, ui.id().with("grid"), Sense::click());
            let painter = ui.painter_at(view);
            let sx = viewport.min.x;
            let sy = viewport.min.y;
            let gx = view.min.x + hdr_w; // screen x of grid origin (no scroll)
            let gy = view.min.y + hdr_h;
            let body = Rect::from_min_max(Pos2::new(gx, gy), view.max);

            let ctx = Ctx { wb, sh, geo, z, fonts: &self.fonts, egui: &egui_ctx, textures: &tex_ids };

            let col_range = |x_from: f32, x_to: f32, x0: f32, lo: u32, hi: u32| -> (u32, u32) {
                let a = find_index(&geo.col_x, (x_from - x0) / z).max(lo);
                let b = (find_index(&geo.col_x, (x_to - x0) / z) + 1).min(hi);
                (a, b.max(a))
            };
            let row_range = |y_from: f32, y_to: f32, y0: f32, lo: u32, hi: u32| -> (u32, u32) {
                let a = find_index(&geo.row_y, (y_from - y0) / z).max(lo);
                let b = (find_index(&geo.row_y, (y_to - y0) / z) + 1).min(hi);
                (a, b.max(a))
            };
            let split_x = gx + frozen_w;
            let split_y = gy + frozen_h;
            let scroll_x0 = gx - sx;
            let scroll_y0 = gy - sy;
            let mut panes = Vec::new();
            // main (scrolling) pane
            let main_clip = Rect::from_min_max(Pos2::new(split_x, split_y), body.max);
            panes.push(Pane {
                clip: main_clip,
                x0: scroll_x0,
                y0: scroll_y0,
                rows: row_range(main_clip.min.y, main_clip.max.y, scroll_y0, fr, geo.nrows()),
                cols: col_range(main_clip.min.x, main_clip.max.x, scroll_x0, fc, geo.ncols()),
            });
            if fr > 0 {
                let clip = Rect::from_min_max(Pos2::new(split_x, gy), Pos2::new(body.max.x, split_y));
                panes.push(Pane {
                    clip,
                    x0: scroll_x0,
                    y0: gy,
                    rows: (0, fr),
                    cols: col_range(clip.min.x, clip.max.x, scroll_x0, fc, geo.ncols()),
                });
            }
            if fc > 0 {
                let clip = Rect::from_min_max(Pos2::new(gx, split_y), Pos2::new(split_x, body.max.y));
                panes.push(Pane {
                    clip,
                    x0: gx,
                    y0: scroll_y0,
                    rows: row_range(clip.min.y, clip.max.y, scroll_y0, fr, geo.nrows()),
                    cols: (0, fc),
                });
            }
            if fr > 0 && fc > 0 {
                let clip = Rect::from_min_max(Pos2::new(gx, gy), Pos2::new(split_x, split_y));
                panes.push(Pane { clip, x0: gx, y0: gy, rows: (0, fr), cols: (0, fc) });
            }
            for p in &panes {
                if p.clip.width() > 0.0 && p.clip.height() > 0.0 {
                    ctx.draw_pane(&painter, p, self.sel);
                }
            }
            // freeze lines
            if fc > 0 {
                painter.vline(split_x - 0.5, gy..=body.max.y, Stroke::new(1.0, Color32::from_gray(120)));
            }
            if fr > 0 {
                painter.hline(gx..=body.max.x, split_y - 0.5, Stroke::new(1.0, Color32::from_gray(120)));
            }

            // ---- headers
            let font = FontId::new(11.0 * 96.0 / 72.0 * z.min(1.5).max(0.6), FontFamily::Proportional);
            let col_hdr = Rect::from_min_max(Pos2::new(gx, view.min.y), Pos2::new(view.max.x, gy));
            painter.rect_filled(col_hdr, 0.0, HDR_BG);
            for (x0, lo, hi, clip) in [
                (gx, 0, fc, Rect::from_min_max(col_hdr.min, Pos2::new(split_x, gy))),
                (scroll_x0, fc, geo.ncols(), Rect::from_min_max(Pos2::new(split_x, view.min.y), col_hdr.max)),
            ] {
                if hi <= lo || clip.width() <= 0.0 {
                    continue;
                }
                let p = painter.with_clip_rect(clip);
                let (a, b) = col_range(clip.min.x, clip.max.x, x0, lo, hi);
                for c in a..b {
                    let l = x0 + geo.col_x[c as usize] * z;
                    let r = x0 + geo.col_x[c as usize + 1] * z;
                    if r - l < 0.5 {
                        continue;
                    }
                    let rect = Rect::from_min_max(Pos2::new(l, view.min.y), Pos2::new(r, gy));
                    if c == self.sel.1 {
                        p.rect_filled(rect, 0.0, HDR_SEL);
                        p.hline(l..=r, gy - 1.0, Stroke::new(2.0, SEL));
                    }
                    p.vline(r - 0.5, rect.y_range(), Stroke::new(1.0, HDR_LINE));
                    p.text(rect.center(), egui::Align2::CENTER_CENTER, xlsx::col_name(c), font.clone(), Color32::from_gray(60));
                }
            }
            painter.hline(view.min.x..=view.max.x, gy - 0.5, Stroke::new(1.0, HDR_LINE));
            let row_hdr = Rect::from_min_max(Pos2::new(view.min.x, gy), Pos2::new(gx, view.max.y));
            painter.rect_filled(row_hdr, 0.0, HDR_BG);
            for (y0, lo, hi, clip) in [
                (gy, 0, fr, Rect::from_min_max(row_hdr.min, Pos2::new(gx, split_y))),
                (scroll_y0, fr, geo.nrows(), Rect::from_min_max(Pos2::new(view.min.x, split_y), row_hdr.max)),
            ] {
                if hi <= lo || clip.height() <= 0.0 {
                    continue;
                }
                let p = painter.with_clip_rect(clip);
                let (a, b) = row_range(clip.min.y, clip.max.y, y0, lo, hi);
                for r in a..b {
                    let t = y0 + geo.row_y[r as usize] * z;
                    let bt = y0 + geo.row_y[r as usize + 1] * z;
                    if bt - t < 0.5 {
                        continue;
                    }
                    let rect = Rect::from_min_max(Pos2::new(view.min.x, t), Pos2::new(gx, bt));
                    if r == self.sel.0 {
                        p.rect_filled(rect, 0.0, HDR_SEL);
                        p.vline(gx - 1.0, t..=bt, Stroke::new(2.0, SEL));
                    }
                    p.hline(rect.x_range(), bt - 0.5, Stroke::new(1.0, HDR_LINE));
                    p.text(rect.center(), egui::Align2::CENTER_CENTER, (r + 1).to_string(), font.clone(), Color32::from_gray(60));
                }
            }
            painter.vline(gx - 0.5, view.min.y..=view.max.y, Stroke::new(1.0, HDR_LINE));
            painter.rect_filled(Rect::from_min_max(view.min, Pos2::new(gx - 1.0, gy - 1.0)), 0.0, HDR_BG);

            // ---- selection by click
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if body.contains(pos) {
                        let (x0, y0) = (
                            if pos.x < split_x { gx } else { scroll_x0 },
                            if pos.y < split_y { gy } else { scroll_y0 },
                        );
                        let c = find_index(&geo.col_x, (pos.x - x0) / z).min(geo.ncols() - 1);
                        let r = find_index(&geo.row_y, (pos.y - y0) / z).min(geo.nrows() - 1);
                        // snap to merge top-left
                        let (r, c) = sh
                            .merges
                            .iter()
                            .find(|m| m.r0 <= r && r <= m.r1 && m.c0 <= c && c <= m.c1)
                            .map(|m| (m.r0, m.c0))
                            .unwrap_or((r, c));
                        new_sel = Some((r, c));
                    }
                }
            }
        });
        // keyboard navigation
        let (mut r, mut c) = new_sel.unwrap_or(self.sel);
        ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::Enter) {
                r = (r + 1).min(geo.nrows() - 1);
            }
            if i.key_pressed(egui::Key::ArrowUp) {
                r = r.saturating_sub(1);
            }
            if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::Tab) {
                c = (c + 1).min(geo.ncols() - 1);
            }
            if i.key_pressed(egui::Key::ArrowLeft) {
                c = c.saturating_sub(1);
            }
        });
        self.sel = (r, c);
    }
}

/// Drawing context for one frame.
struct Ctx<'a> {
    wb: &'a Workbook,
    sh: &'a Sheet,
    geo: &'a Geo,
    z: f32,
    fonts: &'a fonts::FontLib,
    egui: &'a egui::Context,
    textures: &'a HashMap<String, egui::TextureId>,
}

fn has_value(sh: &Sheet, r: u32, c: u32) -> bool {
    sh.cell(r, c).map(|x| !matches!(x.value, Value::Empty)).unwrap_or(false)
}

impl<'a> Ctx<'a> {
    fn x(&self, p: &Pane, c: u32) -> f32 {
        (p.x0 + self.geo.col_x[c.min(self.geo.ncols()) as usize] * self.z).round()
    }
    fn y(&self, p: &Pane, r: u32) -> f32 {
        (p.y0 + self.geo.row_y[r.min(self.geo.nrows()) as usize] * self.z).round()
    }
    fn cell_rect(&self, p: &Pane, r0: u32, c0: u32, r1: u32, c1: u32) -> Rect {
        Rect::from_min_max(Pos2::new(self.x(p, c0), self.y(p, r0)), Pos2::new(self.x(p, c1 + 1), self.y(p, r1 + 1)))
    }

    fn draw_pane(&self, painter: &egui::Painter, p: &Pane, sel: (u32, u32)) {
        let painter = painter.with_clip_rect(p.clip);
        let sh = self.sh;
        let (ra, rb) = p.rows;
        let (ca, cb) = p.cols;
        if ra >= rb || ca >= cb {
            return;
        }
        let nr = (rb - ra + 1) as usize;
        let nc = (cb - ca + 1) as usize;

        // merges touching the visible rows
        let merges: Vec<Range> = sh
            .merges
            .iter()
            .filter(|m| m.r1 >= ra && m.r0 < rb)
            .cloned()
            .collect();
        let vis_merges: Vec<Range> = merges.iter().filter(|m| m.c1 >= ca && m.c0 < cb).cloned().collect();
        let merge_at = |r: u32, c: u32| -> Option<&Range> {
            merges.iter().find(|m| m.r0 <= r && r <= m.r1 && m.c0 <= c && c <= m.c1)
        };

        // fills (including one extra row/col for edge checks)
        let mut fill: Vec<Option<Color32>> = vec![None; nr * nc];
        for r in ra..=rb {
            for c in ca..=cb {
                let (rr, cc) = match merge_at(r, c) {
                    Some(m) => (m.r0, m.c0),
                    None => (r, c),
                };
                let st = sh.style_at(rr, cc);
                fill[((r - ra) as usize) * nc + (c - ca) as usize] = self.wb.fill_color(st);
            }
        }
        let fill_at = |r: u32, c: u32| fill[((r - ra) as usize) * nc + (c - ca) as usize];

        // ---- text layout (needs to run first to know overflow spans)
        let mut suppressed: HashSet<(u32, u32)> = HashSet::new(); // vertical line right of (r,c)
        let mut texts: Vec<TextDraw> = Vec::new();
        let look = 64u32;
        for r in ra..rb {
            let Some(row) = sh.rows.get(&r) else { continue };
            if self.geo.row_y[r as usize + 1] - self.geo.row_y[r as usize] <= 0.0 {
                continue;
            }
            let lo = ca.saturating_sub(look);
            let hi = cb + look;
            let start = row.cells.partition_point(|x| x.col < lo);
            for cell in row.cells[start..].iter().take_while(|x| x.col < hi) {
                if matches!(cell.value, Value::Empty) {
                    continue;
                }
                let c = cell.col;
                if c >= self.geo.ncols() {
                    break;
                }
                if merge_at(r, c).is_some() {
                    continue; // merged cells are drawn below
                }
                if let Some(td) = self.layout_cell(p, r, c, cell, None, &merges, &mut suppressed) {
                    texts.push(td);
                }
            }
        }
        for m in &merges {
            if let Some(cell) = sh.cell(m.r0, m.c0) {
                if !matches!(cell.value, Value::Empty) && m.c1 >= ca.saturating_sub(look) && m.c0 < cb + look {
                    if let Some(td) = self.layout_cell(p, m.r0, m.c0, cell, Some(*m), &merges, &mut suppressed) {
                        texts.push(td);
                    }
                }
            }
        }

        // ---- fills
        for r in ra..rb {
            for c in ca..cb {
                if let Some(col) = fill_at(r, c) {
                    let rect = self.cell_rect(p, r, c, r, c);
                    if rect.width() > 0.0 && rect.height() > 0.0 {
                        painter.rect_filled(rect, 0.0, col);
                    }
                }
            }
        }

        // ---- gridlines
        if sh.show_grid {
            let stroke = Stroke::new(1.0, GRID);
            let in_same_merge = |r0: u32, c0: u32, r1: u32, c1: u32| {
                merges.iter().any(|m| {
                    m.r0 <= r0.min(r1) && r0.max(r1) <= m.r1 && m.c0 <= c0.min(c1) && c0.max(c1) <= m.c1
                })
            };
            // vertical lines: right edge of each col
            for c in ca..cb {
                let x = self.x(p, c + 1) - 0.5;
                if self.geo.col_x[c as usize + 1] - self.geo.col_x[c as usize] <= 0.0 {
                    continue;
                }
                let mut run: Option<f32> = None;
                for r in ra..=rb {
                    let draw = r < rb
                        && fill_at(r, c).is_none()
                        && fill_at(r, c + 1).is_none()
                        && !suppressed.contains(&(r, c))
                        && !in_same_merge(r, c, r, c + 1);
                    let y = self.y(p, r);
                    match (draw, run) {
                        (true, None) => run = Some(y),
                        (false, Some(y0)) => {
                            painter.vline(x, y0..=y, stroke);
                            run = None;
                        }
                        _ => {}
                    }
                }
            }
            for r in ra..rb {
                let y = self.y(p, r + 1) - 0.5;
                if self.geo.row_y[r as usize + 1] - self.geo.row_y[r as usize] <= 0.0 {
                    continue;
                }
                let mut run: Option<f32> = None;
                for c in ca..=cb {
                    let draw = c < cb
                        && fill_at(r, c).is_none()
                        && fill_at(r + 1, c).is_none()
                        && !in_same_merge(r, c, r + 1, c);
                    let x = self.x(p, c);
                    match (draw, run) {
                        (true, None) => run = Some(x - 1.0),
                        (false, Some(x0)) => {
                            painter.hline(x0..=x, y, stroke);
                            run = None;
                        }
                        _ => {}
                    }
                }
            }
        }

        // ---- text
        for t in &texts {
            let tp = painter.with_clip_rect(t.clip.intersect(p.clip));
            for (pos, g, angle) in &t.items {
                let shape = egui::epaint::TextShape::new(*pos, g.clone(), Color32::BLACK).with_angle(*angle);
                tp.add(shape.clone());
                if t.fake_bold {
                    let mut s2 = shape;
                    s2.pos += Vec2::new((0.5 * self.z).max(0.5), 0.0);
                    tp.add(s2);
                }
                if *angle == 0.0 {
                    draw_decorations(&tp, *pos, g);
                }
            }
        }

        // ---- borders
        for r in ra..rb {
            for c in ca..cb {
                let st = sh.style_at(r, c);
                let xf = self.wb.xf(st);
                if xf.border == 0 {
                    continue;
                }
                if let Some(b) = self.wb.styles.borders.get(xf.border) {
                    let rect = self.cell_rect(p, r, c, r, c);
                    let diag_rect = vis_merges
                        .iter()
                        .find(|m| m.r0 == r && m.c0 == c)
                        .map(|m| self.cell_rect(p, m.r0, m.c0, m.r1, m.c1))
                        .unwrap_or(rect);
                    self.draw_border(&painter, rect, diag_rect, b);
                }
            }
        }
        // merges whose top-left lies outside the visible area still need their diagonal etc; skip.

        // ---- selection
        let (sr, scl) = sel;
        let srect = match merge_at(sr, scl) {
            Some(m) => Some(self.cell_rect(p, m.r0, m.c0, m.r1, m.c1)),
            None if sr >= ra && sr < rb && scl >= ca && scl < cb => Some(self.cell_rect(p, sr, scl, sr, scl)),
            None => None,
        };
        if let Some(rc) = srect {
            painter.rect_stroke(rc.expand(0.0), 0.0, Stroke::new(2.0, SEL), egui::StrokeKind::Middle);
        }

        // ---- charts and pictures (floating over the cells, in file order)
        if !sh.charts.is_empty() || !sh.pictures.is_empty() || !sh.shapes.is_empty() {
            let font_name = if self.wb.theme.minor_font.is_empty() { "Calibri" } else { self.wb.theme.minor_font.as_str() };
            let env = chart::Env {
                z: self.z,
                family: self.fonts.family(font_name, false).0,
                date1904: self.wb.date1904,
                theme: &self.wb.theme.colors,
            };
            let emu = 9525.0;
            let anchor_rect = |a: &chart::Anchor| {
                let pt = |a: &(u32, f64, u32, f64)| {
                    Pos2::new(self.x(p, a.0) + (a.1 / emu) as f32 * self.z, self.y(p, a.2) + (a.3 / emu) as f32 * self.z)
                };
                match a {
                    chart::Anchor::TwoCell(f, t) => Rect::from_min_max(pt(f), pt(t)),
                    chart::Anchor::OneCell(f, (cx, cy)) => {
                        Rect::from_min_size(pt(f), Vec2::new((cx / emu) as f32 * self.z, (cy / emu) as f32 * self.z))
                    }
                    chart::Anchor::Absolute((x, y), (cx, cy)) => Rect::from_min_size(
                        Pos2::new(p.x0 + (x / emu) as f32 * self.z, p.y0 + (y / emu) as f32 * self.z),
                        Vec2::new((cx / emu) as f32 * self.z, (cy / emu) as f32 * self.z),
                    ),
                }
            };
            enum Item<'b> {
                Chart(&'b chart::ChartObj),
                Pic(&'b xlsx::Picture),
                Shape(&'b shape::ShapeObj),
            }
            let mut items: Vec<(usize, Item)> = sh
                .charts
                .iter()
                .map(|c| (c.z, Item::Chart(c)))
                .chain(sh.pictures.iter().map(|pc| (pc.z, Item::Pic(pc))))
                .chain(sh.shapes.iter().map(|so| (so.z, Item::Shape(so))))
                .collect();
            items.sort_by_key(|x| x.0);
            let theme_fonts = shape::ThemeFonts {
                minor: if self.wb.theme.minor_font.is_empty() { "Calibri".into() } else { self.wb.theme.minor_font.clone() },
                major: if self.wb.theme.major_font.is_empty() { "Calibri Light".into() } else { self.wb.theme.major_font.clone() },
                minor_ea: self.wb.theme.minor_font_jpan.clone(),
                major_ea: self.wb.theme.major_font_jpan.clone(),
            };
            let family = |name: &str, bold: bool| self.fonts.family(name, bold);
            let senv = shape::Env { z: self.z, family: &family, fonts: &theme_fonts };
            for (_, item) in items {
                match item {
                    Item::Chart(obj) => {
                        let rect = anchor_rect(&obj.anchor);
                        if rect.width() > 2.0 && rect.height() > 2.0 && rect.intersects(p.clip) {
                            chart::draw(&painter, rect, &obj.chart, &env);
                        }
                    }
                    Item::Pic(pc) => {
                        let a = anchor_rect(&pc.anchor);
                        let [x0, y0, x1, y1] = pc.pic.frac;
                        let rect = Rect::from_min_max(
                            Pos2::new(a.left() + x0 * a.width(), a.top() + y0 * a.height()),
                            Pos2::new(a.left() + x1 * a.width(), a.top() + y1 * a.height()),
                        );
                        if rect.width() > 1.0 && rect.height() > 1.0 && rect.intersects(p.clip) {
                            self.draw_picture(&painter, rect, pc);
                        }
                    }
                    Item::Shape(so) => {
                        let rect = anchor_rect(&so.anchor);
                        // rotated shapes / text may extend past the anchor box
                        if rect.expand(rect.width().max(rect.height())).intersects(p.clip) {
                            for leaf in &so.leaves {
                                shape::draw_leaf(&painter, rect, leaf, &senv);
                            }
                        }
                    }
                }
            }
        }
    }

    fn draw_picture(&self, painter: &egui::Painter, rect: Rect, pc: &xlsx::Picture) {
        let Some(tex) = self.textures.get(&pc.key) else {
            // format we cannot decode: show a placeholder like a missing-picture box
            painter.rect_filled(rect, 0.0, Color32::from_gray(242));
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(170)), egui::StrokeKind::Inside);
            painter.with_clip_rect(rect.intersect(painter.clip_rect())).text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("画像 ({}) は表示できません", pc.format),
                FontId::proportional(12.0),
                Color32::from_gray(110),
            );
            return;
        };
        let [l, t, r, b] = pc.pic.crop;
        let (mut u0, mut u1) = (l, 1.0 - r);
        let (mut v0, mut v1) = (t, 1.0 - b);
        if pc.pic.flip_h {
            std::mem::swap(&mut u0, &mut u1);
        }
        if pc.pic.flip_v {
            std::mem::swap(&mut v0, &mut v1);
        }
        let uv = [Pos2::new(u0, v0), Pos2::new(u1, v0), Pos2::new(u1, v1), Pos2::new(u0, v1)];
        let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
        let rot = Rot2::from_angle(pc.pic.rot.to_radians());
        let c = rect.center();
        let mut mesh = egui::Mesh::with_texture(*tex);
        for (q, uvp) in corners.iter().zip(uv) {
            let q = if pc.pic.rot != 0.0 { c + rot * (*q - c) } else { *q };
            mesh.vertices.push(egui::epaint::Vertex { pos: q, uv: uvp, color: Color32::WHITE });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }

    fn border_line(&self, painter: &egui::Painter, a: Pos2, b: Pos2, style: &str, color: Color32) {
        let z = self.z.max(0.5);
        let horiz = (a.y - b.y).abs() < 0.01;
        let (w, dash): (f32, Option<(f32, f32)>) = match style {
            "thin" => (1.0, None),
            "medium" => (2.0, None),
            "thick" => (3.0, None),
            "hair" => (1.0, Some((1.0, 1.0))),
            "dotted" => (1.0, Some((1.0, 1.0))),
            "dashed" => (1.0, Some((3.0 * z, 1.0 * z))),
            "dashDot" | "dashDotDot" => (1.0, Some((5.0 * z, 2.0 * z))),
            "mediumDashed" => (2.0, Some((9.0 * z, 3.0 * z))),
            "mediumDashDot" | "mediumDashDotDot" | "slantDashDot" => (2.0, Some((9.0 * z, 3.0 * z))),
            "double" => {
                let off = if horiz { Vec2::new(0.0, 1.0) } else { Vec2::new(1.0, 0.0) };
                let s = Stroke::new(1.0, color);
                painter.line_segment([a - off, b - off], s);
                painter.line_segment([a + off, b + off], s);
                return;
            }
            _ => return,
        };
        // offset odd widths to pixel centres
        let shift = if w as i32 % 2 == 1 { 0.5 } else { 0.0 };
        let off = if horiz { Vec2::new(0.0, -shift) } else { Vec2::new(-shift, 0.0) };
        // extend to cover joints
        let ext = if horiz { Vec2::new(w / 2.0, 0.0) } else { Vec2::new(0.0, w / 2.0) };
        let (a, b) = (a + off - ext, b + off + ext);
        let stroke = Stroke::new(w, color);
        match dash {
            None => {
                painter.line_segment([a, b], stroke);
            }
            Some((d, g)) => {
                for s in Shape::dashed_line(&[a, b], stroke, d, g) {
                    painter.add(s);
                }
            }
        }
    }

    fn draw_border(&self, painter: &egui::Painter, rect: Rect, diag: Rect, b: &xlsx::Border) {
        let col = |c: &xlsx::ColorSpec| self.wb.color(c).unwrap_or(Color32::BLACK);
        if !b.top.style.is_empty() {
            self.border_line(painter, rect.left_top(), rect.right_top(), &b.top.style, col(&b.top.color));
        }
        if !b.bottom.style.is_empty() {
            self.border_line(painter, rect.left_bottom(), rect.right_bottom(), &b.bottom.style, col(&b.bottom.color));
        }
        if !b.left.style.is_empty() {
            self.border_line(painter, rect.left_top(), rect.left_bottom(), &b.left.style, col(&b.left.color));
        }
        if !b.right.style.is_empty() {
            self.border_line(painter, rect.right_top(), rect.right_bottom(), &b.right.style, col(&b.right.color));
        }
        if !b.diagonal.style.is_empty() {
            let w = match b.diagonal.style.as_str() {
                "medium" | "mediumDashed" => 2.0,
                "thick" => 3.0,
                _ => 1.0,
            };
            let s = Stroke::new(w, col(&b.diagonal.color));
            if b.diag_down {
                painter.line_segment([diag.left_top(), diag.right_bottom()], s);
            }
            if b.diag_up {
                painter.line_segment([diag.left_bottom(), diag.right_top()], s);
            }
        }
    }

    fn text_format(&self, f: &xlsx::Font, color_override: Option<Color32>, scale: f32) -> (TextFormat, bool) {
        let (family, fake_bold) = self.fonts.family(&f.name, f.bold);
        let mut size = f.size * 96.0 / 72.0 * self.z * scale;
        let mut valign = Align::BOTTOM;
        if f.vert_align != 0 {
            size *= 0.66;
            valign = if f.vert_align == 1 { Align::TOP } else { Align::BOTTOM };
        }
        let color = color_override.or_else(|| self.wb.color(&f.color)).unwrap_or(Color32::BLACK);
        let tf = TextFormat {
            font_id: FontId::new(size.max(1.0), family),
            color,
            italics: f.italic,
            // width 0 = marker only; drawn by `draw_decorations`
            underline: if f.underline > 0 { Stroke::new(0.0, color) } else { Stroke::NONE },
            strikethrough: if f.strike { Stroke::new(0.0, color) } else { Stroke::NONE },
            valign,
            ..Default::default()
        };
        (tf, fake_bold)
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_cell(
        &self,
        p: &Pane,
        r: u32,
        c: u32,
        cell: &xlsx::Cell,
        merge: Option<Range>,
        merges: &[Range],
        suppressed: &mut HashSet<(u32, u32)>,
    ) -> Option<TextDraw> {
        let wb = self.wb;
        let sh = self.sh;
        let xf = wb.xf(cell.style);
        let font = wb.font(xf.font);
        let z = self.z;
        let pad = (2.0 * z).max(1.0);
        let rect = match merge {
            Some(m) => self.cell_rect(p, m.r0, m.c0, m.r1, m.c1),
            None => self.cell_rect(p, r, c, r, c),
        };
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        let code = wb.num_fmt_code(cell.style);
        let is_number = matches!(cell.value, Value::Number(_));

        // ---- content
        let mut formatted: Option<Formatted> = None;
        let mut rich: Option<Arc<Vec<xlsx::Run>>> = None;
        match &cell.value {
            Value::Number(n) => formatted = Some(numfmt::format_number(*n, &code, wb.date1904)),
            Value::Str(s) => {
                formatted = Some(numfmt::format_text(s, &code).unwrap_or(Formatted {
                    pieces: vec![Piece::Text(s.clone())],
                    ..Default::default()
                }))
            }
            Value::Rich(runs) => rich = Some(runs.clone()),
            Value::Bool(b) => {
                formatted = Some(Formatted { pieces: vec![Piece::Text(if *b { "TRUE" } else { "FALSE" }.into())], ..Default::default() })
            }
            Value::Error(e) => formatted = Some(Formatted { pieces: vec![Piece::Text(e.clone())], ..Default::default() }),
            Value::Empty => return None,
        }

        let al = &xf.align;
        let mut halign = match al.horizontal.as_str() {
            "left" => "left",
            "center" => "center",
            "right" => "right",
            "fill" => "fill",
            "justify" | "distributed" => "justify",
            "centerContinuous" => "centerContinuous",
            _ => match cell.value {
                Value::Number(_) => "right",
                Value::Bool(_) | Value::Error(_) => "center",
                _ => "left",
            },
        };
        let rotation = al.rotation;
        let wrap = (al.wrap || halign == "justify" || al.vertical == "justify" || al.vertical == "distributed") && rotation == 0;
        let indent = al.indent as f32 * 3.0 * self.geo.mdw * z;
        let avail = (rect.width() - 2.0 * pad - indent).max(1.0);

        let has_fill_piece = formatted.as_ref().map(|f| f.pieces.iter().any(|p| matches!(p, Piece::Fill(_)))).unwrap_or(false);

        // build job(s)
        let build = |scale: f32, fmt: &Formatted| -> (Vec<LayoutJob>, bool) {
            let (tf, fb) = self.text_format(font, fmt.color, scale);
            let mut jobs = vec![LayoutJob::default()];
            for piece in &fmt.pieces {
                match piece {
                    Piece::Text(t) => jobs.last_mut().unwrap().append(t, 0.0, tf.clone()),
                    Piece::Space(ch) => {
                        let mut t2 = tf.clone();
                        t2.color = Color32::TRANSPARENT;
                        t2.underline = Stroke::NONE;
                        t2.strikethrough = Stroke::NONE;
                        jobs.last_mut().unwrap().append(&ch.to_string(), 0.0, t2);
                    }
                    Piece::Fill(_) => jobs.push(LayoutJob::default()),
                }
            }
            (jobs, fb)
        };
        let build_rich = |scale: f32, runs: &[xlsx::Run]| -> (LayoutJob, bool) {
            let mut job = LayoutJob::default();
            let mut fb_any = false;
            for run in runs {
                let f = run.font.as_ref().unwrap_or(font);
                let (tf, fb) = self.text_format(f, None, scale);
                fb_any |= fb;
                job.append(&run.text, 0.0, tf);
            }
            (job, fb_any)
        };

        let layout = |mut job: LayoutJob, align: Align, wrap_w: Option<f32>| -> Arc<Galley> {
            // egui's halign trims edge spaces (breaks `_)` padding), so single lines are
            // laid out left-aligned and positioned manually.
            job.halign = if wrap_w.is_none() && !job.text.contains('\n') { Align::LEFT } else { align };
            if let Some(w) = wrap_w {
                job.wrap.max_width = w;
            }
            self.egui.fonts_mut(|f| f.layout_job(job))
        };

        if rotation == 255 && (halign == "left" || halign == "justify") {
            halign = "center";
        }
        let text_align = match halign {
            "center" | "centerContinuous" => Align::Center,
            "right" => Align::RIGHT,
            _ => Align::LEFT,
        };

        // ---- vertical stacked text (rotation 255)
        let mut scale = 1.0f32;
        let (mut galley, fake_bold, right_galley) = if let Some(runs) = &rich {
            let (mut job, fb) = build_rich(1.0, runs);
            if rotation == 255 {
                stack_vertical(&mut job);
            }
            let mut g = layout(job.clone(), if rotation == 255 { Align::Center } else { text_align }, wrap.then_some(avail));
            if al.shrink && !wrap && g.size().x > avail {
                scale = avail / g.size().x;
                let (j2, _) = build_rich(scale, runs);
                g = layout(j2, text_align, None);
            }
            (g, fb, None)
        } else {
            let mut fmt = formatted.clone().unwrap();
            if halign == "fill" {
                let txt = fmt.plain_text();
                let (jobs, _) = build(1.0, &fmt);
                let g = layout(jobs[0].clone(), Align::LEFT, None);
                if g.size().x > 0.0 && !txt.is_empty() {
                    let n = ((avail / g.size().x).floor() as usize).max(1);
                    fmt.pieces = vec![Piece::Text(txt.repeat(n))];
                }
                halign = "left";
            }
            let (mut jobs, fb) = build(1.0, &fmt);
            if rotation == 255 {
                stack_vertical(&mut jobs[0]);
            }
            let align = if rotation == 255 { Align::Center } else if has_fill_piece { Align::LEFT } else { text_align };
            let mut g = layout(jobs[0].clone(), align, (wrap && !has_fill_piece).then_some(avail));
            let mut rg = if jobs.len() > 1 { Some(layout(jobs[1].clone(), Align::RIGHT, None)) } else { None };
            let width = |g: &Arc<Galley>, rg: &Option<Arc<Galley>>| g.size().x + rg.as_ref().map(|x| x.size().x).unwrap_or(0.0);
            if al.shrink && !wrap && width(&g, &rg) > avail {
                scale = avail / width(&g, &rg);
                let (j2, _) = build(scale, &fmt);
                g = layout(j2[0].clone(), align, None);
                rg = j2.get(1).map(|j| layout(j.clone(), Align::RIGHT, None));
            }
            // numbers that don't fit
            if is_number && rotation == 0 && width(&g, &rg) > avail + 0.5 {
                let mut done = false;
                if fmt.general {
                    if let Value::Number(n) = cell.value {
                        for chars in (1..11).rev() {
                            let s = numfmt::general(n, chars);
                            let f2 = Formatted { pieces: vec![Piece::Text(s)], ..fmt.clone() };
                            let (j2, _) = build(scale, &f2);
                            let g2 = layout(j2[0].clone(), align, None);
                            if g2.size().x <= avail + 0.5 && !numfmt::general(n, chars).starts_with('#') {
                                // reject if precision collapses to nothing meaningful
                                g = g2;
                                rg = None;
                                done = true;
                                break;
                            }
                        }
                    }
                }
                if !done {
                    let (jh, _) = build(scale, &Formatted { pieces: vec![Piece::Text("#".into())], ..fmt.clone() });
                    let gh = layout(jh[0].clone(), Align::LEFT, None);
                    let n = ((avail / gh.size().x.max(1.0)).floor() as usize).max(1);
                    let (j2, _) = build(scale, &Formatted { pieces: vec![Piece::Text("#".repeat(n))], ..fmt.clone() });
                    g = layout(j2[0].clone(), text_align, None);
                    rg = None;
                }
            }
            (g, fb, rg)
        };
        let _ = &mut galley;

        let gsize = galley.size();
        let mut clip = rect;

        // ---- rotated text
        if rotation != 0 && rotation != 255 {
            let deg = if rotation <= 90 { rotation as f32 } else { -((rotation - 90) as f32) };
            let th = -deg.to_radians(); // egui rotates clockwise
            let (w, h) = (gsize.x, gsize.y);
            let bw = (w * th.cos()).abs() + (h * th.sin()).abs();
            let bh = (w * th.sin()).abs() + (h * th.cos()).abs();
            let cx = match halign {
                "left" => rect.left() + pad + indent + bw / 2.0,
                "right" => rect.right() - pad - bw / 2.0,
                _ => rect.center().x,
            };
            let cy = match al.vertical.as_str() {
                "top" => rect.top() + pad + bh / 2.0,
                "center" | "distributed" | "justify" => rect.center().y,
                _ => rect.bottom() - pad - bh / 2.0,
            };
            let rot = Rot2::from_angle(th);
            let pos = Pos2::new(cx, cy) - rot * Vec2::new(w / 2.0, h / 2.0);
            return Some(TextDraw { items: vec![(pos, galley, th)], clip, fake_bold });
        }

        // ---- horizontal span for overflow
        let ncols = self.geo.ncols();
        let mut x_left = rect.left();
        let mut x_right = rect.right();
        let content_w = gsize.x + right_galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
        let can_overflow = merge.is_none() && !wrap && !is_number && !has_fill_piece && rotation == 0 && !al.shrink;
        let free = |cc: u32| -> bool {
            !has_value(sh, r, cc) && !merges.iter().any(|m| m.r0 <= r && r <= m.r1 && m.c0 <= cc && cc <= m.c1)
        };
        if halign == "centerContinuous" && merge.is_none() {
            let mut c1 = c;
            while c1 + 1 < ncols && free(c1 + 1) && wb.xf(sh.style_at(r, c1 + 1)).align.horizontal == "centerContinuous" {
                c1 += 1;
            }
            x_right = self.x(p, c1 + 1);
            for k in c..c1 {
                suppressed.insert((r, k));
            }
        }
        if can_overflow && content_w + indent > rect.width() - 2.0 * pad {
            let need = content_w + indent + 2.0 * pad;
            match halign {
                "left" => {
                    let mut c1 = c;
                    while x_right - x_left < need && c1 + 1 < ncols && free(c1 + 1) {
                        suppressed.insert((r, c1));
                        c1 += 1;
                        x_right = self.x(p, c1 + 1);
                    }
                }
                "right" => {
                    let mut c0 = c;
                    while x_right - x_left < need && c0 > 0 && free(c0 - 1) {
                        c0 -= 1;
                        suppressed.insert((r, c0));
                        x_left = self.x(p, c0);
                    }
                }
                "center" => {
                    let (mut c0, mut c1) = (c, c);
                    let cx = rect.center().x;
                    let mut lok = true;
                    let mut rok = true;
                    while (lok || rok) && (x_right - cx < need / 2.0 || cx - x_left < need / 2.0) {
                        if rok && x_right - cx < need / 2.0 {
                            if c1 + 1 < ncols && free(c1 + 1) {
                                suppressed.insert((r, c1));
                                c1 += 1;
                                x_right = self.x(p, c1 + 1);
                            } else {
                                rok = false;
                            }
                        } else {
                            rok = false;
                        }
                        if lok && cx - x_left < need / 2.0 {
                            if c0 > 0 && free(c0 - 1) {
                                c0 -= 1;
                                suppressed.insert((r, c0));
                                x_left = self.x(p, c0);
                            } else {
                                lok = false;
                            }
                        } else {
                            lok = false;
                        }
                    }
                }
                _ => {}
            }
            clip = Rect::from_min_max(Pos2::new(x_left, rect.top()), Pos2::new(x_right, rect.bottom()));
        } else if halign == "centerContinuous" {
            clip = Rect::from_min_max(Pos2::new(x_left, rect.top()), Pos2::new(x_right, rect.bottom()));
        }

        let span = Rect::from_min_max(Pos2::new(x_left, rect.top()), Pos2::new(x_right, rect.bottom()));
        let y = match al.vertical.as_str() {
            "top" => rect.top() + pad * 0.5,
            "center" | "distributed" | "justify" => rect.center().y - gsize.y / 2.0,
            _ => rect.bottom() - gsize.y - (1.0 * z).max(0.5),
        };
        let mut items = Vec::new();
        if let Some(rg) = right_galley {
            // accounting style: left part at left edge, right part at right edge
            items.push((Pos2::new(rect.left() + pad + indent, y), galley, 0.0));
            let rx = rect.right() - pad - rg.rect.max.x;
            items.push((Pos2::new(rx, y + gsize.y - rg.size().y), rg, 0.0));
        } else {
            let anchor_x = match text_align {
                Align::Center => {
                    if halign == "centerContinuous" { span.center().x } else { rect.center().x }
                }
                Align::Max => rect.right() - pad - indent,
                _ => rect.left() + pad + indent,
            };
            // when overflowing to the left for right-aligned text, anchor stays at the right edge
            let f = match text_align {
                Align::Center => 0.5,
                Align::Max => 1.0,
                _ => 0.0,
            };
            let x = anchor_x - gsize.x * f - galley.rect.min.x;
            items.push((Pos2::new(x, y), galley, 0.0));
        }
        Some(TextDraw { items, clip, fake_bold })
    }
}

/// Underline / strikethrough, positioned like Excel (relative to the baseline).
fn draw_decorations(p: &egui::Painter, origin: Pos2, g: &Galley) {
    let job = &g.job;
    if !job.sections.iter().any(|s| {
        s.format.underline.color != Color32::TRANSPARENT || s.format.strikethrough.color != Color32::TRANSPARENT
    }) {
        return;
    }
    // walk the text in order to find each glyph's section
    let mut chars = job.text.char_indices();
    for prow in &g.rows {
        for gl in &prow.row.glyphs {
            let mut byte = None;
            for (i, ch) in chars.by_ref() {
                if ch == gl.chr {
                    byte = Some(i);
                    break;
                }
            }
            let Some(byte) = byte else { return };
            let Some(sec) = job.sections.iter().find(|s| s.byte_range.contains(&byte)) else { continue };
            let f = &sec.format;
            let base = origin + prow.pos.to_vec2() + gl.pos.to_vec2();
            let size = f.font_id.size;
            let w = (size / 15.0).max(1.0).round();
            let odd = if w as i32 % 2 == 1 { 0.5 } else { 0.0 };
            let (x0, x1) = (base.x, base.x + gl.advance_width);
            if f.underline.color != Color32::TRANSPARENT {
                let y = (base.y + size * 0.1).round() + odd;
                p.hline(x0..=x1, y, Stroke::new(w, f.underline.color));
            }
            if f.strikethrough.color != Color32::TRANSPARENT {
                let y = (base.y - size * 0.3).round() + odd;
                p.hline(x0..=x1, y, Stroke::new(w, f.strikethrough.color));
            }
        }
    }
}

fn stack_vertical(job: &mut LayoutJob) {
    // insert newlines between characters, keeping sections aligned
    let old = std::mem::take(&mut job.text);
    let sections = std::mem::take(&mut job.sections);
    for s in sections {
        let part = &old[s.byte_range.clone()];
        let mut t = String::new();
        for ch in part.chars() {
            if !job.text.is_empty() || !t.is_empty() {
                t.push('\n');
            }
            t.push(ch);
        }
        job.append(&t, 0.0, s.format);
    }
}

