//! Maps Excel font names to installed font files and registers them with egui.

use egui::{self, FontData, FontDefinitions, FontFamily};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Candidate (file name, ttc index). File names are matched case-insensitively.
type Cand = (&'static str, u32);

struct Entry {
    keys: &'static [&'static str],
    regular: &'static [Cand],
    bold: &'static [Cand],
}

const TABLE: &[Entry] = &[
    Entry { keys: &["calibri"], regular: &[("calibri.ttf", 0), ("carlito-regular.ttf", 0)], bold: &[("calibrib.ttf", 0), ("carlito-bold.ttf", 0)] },
    Entry { keys: &["calibrilight"], regular: &[("calibril.ttf", 0), ("carlito-regular.ttf", 0)], bold: &[("calibrib.ttf", 0)] },
    Entry { keys: &["arial"], regular: &[("arial.ttf", 0), ("liberationsans-regular.ttf", 0), ("arimo-regular.ttf", 0)], bold: &[("arialbd.ttf", 0), ("arial bold.ttf", 0), ("liberationsans-bold.ttf", 0), ("arimo-bold.ttf", 0)] },
    Entry { keys: &["timesnewroman", "times"], regular: &[("times.ttf", 0), ("times new roman.ttf", 0), ("liberationserif-regular.ttf", 0), ("tinos-regular.ttf", 0)], bold: &[("timesbd.ttf", 0), ("times new roman bold.ttf", 0), ("liberationserif-bold.ttf", 0)] },
    Entry { keys: &["couriernew", "courier"], regular: &[("cour.ttf", 0), ("courier new.ttf", 0), ("liberationmono-regular.ttf", 0)], bold: &[("courbd.ttf", 0), ("liberationmono-bold.ttf", 0)] },
    Entry { keys: &["cambria"], regular: &[("cambria.ttc", 0), ("caladea-regular.ttf", 0)], bold: &[("cambriab.ttf", 0), ("caladea-bold.ttf", 0)] },
    Entry { keys: &["century"], regular: &[("century.ttf", 0)], bold: &[] },
    Entry { keys: &["centurygothic"], regular: &[("gothic.ttf", 0)], bold: &[("gothicb.ttf", 0)] },
    Entry { keys: &["tahoma"], regular: &[("tahoma.ttf", 0)], bold: &[("tahomabd.ttf", 0)] },
    Entry { keys: &["verdana"], regular: &[("verdana.ttf", 0)], bold: &[("verdanab.ttf", 0)] },
    Entry { keys: &["segoeui"], regular: &[("segoeui.ttf", 0)], bold: &[("segoeuib.ttf", 0)] },
    Entry { keys: &["consolas"], regular: &[("consola.ttf", 0)], bold: &[("consolab.ttf", 0)] },
    Entry { keys: &["georgia"], regular: &[("georgia.ttf", 0)], bold: &[("georgiab.ttf", 0)] },
    Entry { keys: &["meiryo", "メイリオ"], regular: &[("meiryo.ttc", 0)], bold: &[("meiryob.ttc", 0)] },
    Entry { keys: &["meiryoui"], regular: &[("meiryo.ttc", 2)], bold: &[("meiryob.ttc", 2)] },
    Entry { keys: &["msgothic", "msゴシック"], regular: &[("msgothic.ttc", 0), ("ipag.ttf", 0), ("ipaexg.ttf", 0)], bold: &[] },
    Entry { keys: &["mspgothic", "mspゴシック"], regular: &[("msgothic.ttc", 2), ("ipagp.ttf", 0), ("ipaexg.ttf", 0)], bold: &[] },
    Entry { keys: &["msuigothic"], regular: &[("msgothic.ttc", 1), ("ipagp.ttf", 0)], bold: &[] },
    Entry { keys: &["msmincho", "ms明朝"], regular: &[("msmincho.ttc", 0), ("ipam.ttf", 0), ("ipaexm.ttf", 0)], bold: &[] },
    Entry { keys: &["mspmincho", "msp明朝"], regular: &[("msmincho.ttc", 1), ("ipamp.ttf", 0), ("ipaexm.ttf", 0)], bold: &[] },
    Entry { keys: &["yugothic", "游ゴシック", "yugothicregular", "游ゴシックregular"], regular: &[("yugothr.ttc", 0), ("yugothm.ttc", 0), ("yugothic-regular.otf", 0), ("yu gothic regular.otf", 0)], bold: &[("yugothb.ttc", 0), ("yugothic-bold.otf", 0)] },
    Entry { keys: &["yugothicmedium", "游ゴシックmedium"], regular: &[("yugothm.ttc", 0), ("yugothr.ttc", 0)], bold: &[("yugothb.ttc", 0)] },
    Entry { keys: &["yugothicui"], regular: &[("yugothr.ttc", 1)], bold: &[("yugothb.ttc", 1)] },
    Entry { keys: &["yumincho", "游明朝"], regular: &[("yumin.ttf", 0), ("yuminchodemibold.ttf", 0)], bold: &[("yumindb.ttf", 0)] },
    Entry { keys: &["bizudpgothic", "bizudpゴシック"], regular: &[("biz-udgothicr.ttc", 1), ("bizudpgothic-regular.ttf", 0)], bold: &[("biz-udgothicb.ttc", 1), ("bizudpgothic-bold.ttf", 0)] },
    Entry { keys: &["bizudgothic", "bizudゴシック"], regular: &[("biz-udgothicr.ttc", 0), ("bizudgothic-regular.ttf", 0)], bold: &[("biz-udgothicb.ttc", 0), ("bizudgothic-bold.ttf", 0)] },
    Entry { keys: &["bizudpmincho", "bizudp明朝medium", "bizudp明朝"], regular: &[("biz-udminchom.ttc", 1)], bold: &[] },
];

/// Fallback for Latin text (Excel default fonts or metric-compatible substitutes).
const LATIN_FALLBACK: &[Cand] = &[
    ("calibri.ttf", 0),
    ("carlito-regular.ttf", 0),
    ("arial.ttf", 0),
    ("liberationsans-regular.ttf", 0),
    ("helvetica.ttc", 0),
    ("dejavusans.ttf", 0),
];
const LATIN_BOLD_FALLBACK: &[Cand] = &[
    ("calibrib.ttf", 0),
    ("carlito-bold.ttf", 0),
    ("arialbd.ttf", 0),
    ("liberationsans-bold.ttf", 0),
    ("dejavusans-bold.ttf", 0),
];
/// UI typeface (docs/design.md): BIZ UDPGothic, preinstalled on Windows 10+.
const UI_FONT: &[Cand] = &[("biz-udgothicr.ttc", 1), ("bizudpgothic-regular.ttf", 0)];
const UI_FONT_BOLD: &[Cand] = &[("biz-udgothicb.ttc", 1), ("bizudpgothic-bold.ttf", 0)];

/// Fallback for Japanese text.
const CJK_FALLBACK: &[Cand] = &[
    ("yugothr.ttc", 0),
    ("yugothm.ttc", 0),
    ("meiryo.ttc", 0),
    ("msgothic.ttc", 2),
    ("ヒラギノ角ゴシック w3.ttc", 0),
    ("hiragino sans gb.ttc", 0),
    ("notosanscjk-regular.ttc", 0),
    ("notosanscjkjp-regular.otf", 0),
    ("notosansjp-regular.otf", 0),
    ("notosansjp-regular.ttf", 0),
    ("ipagp.ttf", 0),
    ("ipaexg.ttf", 0),
    ("ipag.ttf", 0),
    ("droidsansfallbackfull.ttf", 0),
    ("wqy-microhei.ttc", 0),
];
const CJK_BOLD_FALLBACK: &[Cand] = &[
    ("yugothb.ttc", 0),
    ("meiryob.ttc", 0),
    ("ヒラギノ角ゴシック w6.ttc", 0),
    ("notosanscjk-bold.ttc", 0),
    ("notosanscjkjp-bold.otf", 0),
    ("notosansjp-bold.otf", 0),
];

pub fn normalize(name: &str) -> String {
    name.chars()
        .map(|c| {
            let u = c as u32;
            if (0xFF01..=0xFF5E).contains(&u) {
                char::from_u32(u - 0xFEE0).unwrap()
            } else {
                c
            }
        })
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn font_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        v.push(PathBuf::from(windir).join("Fonts"));
        if let Ok(l) = std::env::var("LOCALAPPDATA") {
            v.push(PathBuf::from(l).join("Microsoft\\Windows\\Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        v.push("/System/Library/Fonts".into());
        v.push("/System/Library/Fonts/Supplemental".into());
        v.push("/Library/Fonts".into());
        v.push("/Applications/Microsoft Excel.app/Contents/Resources/DFonts".into());
        if let Ok(h) = std::env::var("HOME") {
            v.push(PathBuf::from(h).join("Library/Fonts"));
        }
    } else {
        v.push("/usr/share/fonts".into());
        v.push("/usr/local/share/fonts".into());
        if let Ok(h) = std::env::var("HOME") {
            v.push(PathBuf::from(&h).join(".fonts"));
            v.push(PathBuf::from(&h).join(".local/share/fonts"));
        }
    }
    v
}

fn index_dir(dir: &Path, depth: u32, out: &mut HashMap<String, PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 4 {
                index_dir(&p, depth + 1, out);
            }
        } else if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
            let l = n.to_lowercase();
            if l.ends_with(".ttf") || l.ends_with(".ttc") || l.ends_with(".otf") || l.ends_with(".otc") {
                out.entry(l).or_insert(p);
            }
        }
    }
}

/// Bold UI text (egui's "strong" only changes the colour).
pub const UI_BOLD: &str = "ui-bold";

pub struct FontLib {
    files: HashMap<String, PathBuf>,
    defs: FontDefinitions,
    loaded: HashSet<String>,
    /// normalized excel name -> (regular family, bold family or None)
    map: HashMap<String, (FontFamily, Option<FontFamily>)>,
    fallback_chain: Vec<String>,
    bold_fallback_chain: Vec<String>,
    pub dirty: bool,
    bold_real: bool,
}

impl FontLib {
    pub fn new() -> Self {
        let mut files = HashMap::new();
        for d in font_dirs() {
            index_dir(&d, 0, &mut files);
        }
        let mut lib = FontLib {
            files,
            defs: FontDefinitions::default(),
            loaded: HashSet::new(),
            map: HashMap::new(),
            fallback_chain: vec![],
            bold_fallback_chain: vec![],
            dirty: true,
            bold_real: false,
        };
        let egui_defaults: Vec<String> =
            lib.defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        let latin = lib.load_first(LATIN_FALLBACK);
        let cjk = lib.load_first(CJK_FALLBACK);
        let latin_b = lib.load_first(LATIN_BOLD_FALLBACK);
        let cjk_b = lib.load_first(CJK_BOLD_FALLBACK);
        lib.bold_real = latin_b.is_some() && cjk_b.is_some();
        lib.fallback_chain = latin.iter().chain(cjk.iter()).cloned().chain(egui_defaults.iter().cloned()).collect();
        lib.bold_fallback_chain = latin_b
            .iter()
            .chain(cjk_b.iter())
            .chain(latin.iter())
            .chain(cjk.iter())
            .cloned()
            .chain(egui_defaults.iter().cloned())
            .collect();
        // UI font: BIZ UDPGothic, then the Japanese fallback, then egui's own fonts
        let ui = lib.load_first(UI_FONT);
        let ui_b = lib.load_first(UI_FONT_BOLD);
        let ui_chain: Vec<String> =
            ui.iter().chain(cjk.iter()).cloned().chain(egui_defaults.iter().cloned()).collect();
        let ui_b_chain: Vec<String> =
            ui_b.iter().chain(cjk_b.iter()).cloned().chain(ui_chain.iter().cloned()).collect();
        lib.defs.families.insert(FontFamily::Proportional, ui_chain.clone());
        lib.defs.families.insert(FontFamily::Name(UI_BOLD.into()), ui_b_chain);
        let mono = lib.defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
        lib.defs.families.insert(FontFamily::Monospace, mono.into_iter().chain(cjk.iter().cloned()).collect());
        lib.defs.families.insert(FontFamily::Name("xl-default".into()), lib.fallback_chain.clone());
        lib.defs.families.insert(FontFamily::Name("xl-default-b".into()), lib.bold_fallback_chain.clone());
        lib
    }

    fn load(&mut self, cand: &Cand) -> Option<String> {
        let key = format!("{}#{}", cand.0, cand.1);
        if self.loaded.contains(&key) {
            return Some(key);
        }
        let path = self.files.get(cand.0)?;
        // Map the file instead of reading it: Japanese fonts are 5-20 MB each and only the
        // glyphs in use are touched, so this keeps the memory use down.
        let file = std::fs::File::open(path).ok()?;
        // SAFETY: font files are not modified while the viewer runs; the map lives until exit.
        let map: &'static memmap2::Mmap = Box::leak(Box::new(unsafe { memmap2::Mmap::map(&file) }.ok()?));
        let mut fd = FontData::from_static(&map[..]);
        fd.index = cand.1;
        self.defs.font_data.insert(key.clone(), Arc::new(fd));
        self.loaded.insert(key.clone());
        self.dirty = true;
        Some(key)
    }

    fn load_first(&mut self, cands: &[Cand]) -> Option<String> {
        cands.iter().find_map(|c| self.load(c))
    }

    /// Ensure an Excel font name is registered. Returns nothing; use `family`.
    pub fn ensure(&mut self, excel_name: &str) {
        let n = normalize(excel_name);
        if self.map.contains_key(&n) {
            return;
        }
        let entry = TABLE.iter().find(|e| e.keys.iter().any(|k| normalize(k) == n));
        let (reg, bold) = match entry {
            Some(e) => (self.load_first(e.regular), self.load_first(e.bold)),
            None => {
                // try direct file-name match, e.g. "Aptos" -> aptos.ttf
                let r = self.load_first(&[(leak(format!("{n}.ttf")), 0), (leak(format!("{n}.otf")), 0), (leak(format!("{n}.ttc")), 0)]);
                let b = self.load_first(&[(leak(format!("{n}-bold.ttf")), 0), (leak(format!("{n}bd.ttf")), 0), (leak(format!("{n}b.ttf")), 0)]);
                (r, b)
            }
        };
        let fam_r = match &reg {
            Some(k) => {
                let fam = FontFamily::Name(format!("xl:{n}").into());
                let chain = std::iter::once(k.clone()).chain(self.fallback_chain.iter().cloned()).collect();
                self.defs.families.insert(fam.clone(), chain);
                fam
            }
            None => FontFamily::Name("xl-default".into()),
        };
        let fam_b = match (&bold, &reg) {
            (Some(b), _) => {
                let fam = FontFamily::Name(format!("xl:{n}:b").into());
                let chain = std::iter::once(b.clone()).chain(self.bold_fallback_chain.iter().cloned()).collect();
                self.defs.families.insert(fam.clone(), chain);
                Some(fam)
            }
            (None, None) if self.bold_real => Some(FontFamily::Name("xl-default-b".into())),
            _ => None, // fake bold over the regular face
        };
        self.map.insert(n, (fam_r, fam_b));
        self.dirty = true;
    }

    /// (family, needs fake bold)
    pub fn family(&self, excel_name: &str, bold: bool) -> (FontFamily, bool) {
        let n = normalize(excel_name);
        match self.map.get(&n) {
            Some((r, b)) => {
                if bold {
                    match b {
                        Some(b) => (b.clone(), false),
                        None => (r.clone(), true),
                    }
                } else {
                    (r.clone(), false)
                }
            }
            None if bold && self.bold_real => (FontFamily::Name("xl-default-b".into()), false),
            None => (FontFamily::Name("xl-default".into()), bold),
        }
    }

    pub fn apply(&mut self, ctx: &egui::Context) {
        if self.dirty {
            ctx.set_fonts(self.defs.clone());
            self.dirty = false;
        }
    }
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Approximate max digit width (px at 100%) and default row height (pt) for a font.
pub fn metrics_for(name: &str, size_pt: f32) -> (f32, f32) {
    let n = normalize(name);
    let px = size_pt * 96.0 / 72.0;
    let (digit_ratio, row_ratio) = if n.contains("游") || n.contains("yu") {
        (0.55, 18.75 / 11.0)
    } else if n.contains("meiryo") || n.contains("メイリオ") {
        (0.6, 18.75 / 11.0)
    } else if n.contains("ゴシック") || n.contains("gothic") || n.contains("明朝") || n.contains("mincho") {
        (0.55, 13.5 / 11.0)
    } else if n.contains("arial") {
        (0.556, 12.75 / 10.0)
    } else if n.contains("aptos") {
        (0.52, 16.5 / 11.0)
    } else {
        (0.507, 15.0 / 11.0)
    };
    ((px * digit_ratio).round().max(1.0), (size_pt * row_ratio * 4.0).round() / 4.0)
}
