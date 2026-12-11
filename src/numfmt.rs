//! Excel number-format engine.

use eframe::egui::Color32;

/// Built-in number formats (Japanese locale for locale-dependent ids).
pub fn builtin(id: u32) -> &'static str {
    match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "\"¥\"#,##0;\"¥\"\\-#,##0",
        6 => "\"¥\"#,##0;[Red]\"¥\"\\-#,##0",
        7 => "\"¥\"#,##0.00;\"¥\"\\-#,##0.00",
        8 => "\"¥\"#,##0.00;[Red]\"¥\"\\-#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "yyyy/m/d",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "yyyy/m/d h:mm",
        27 | 36 | 50 | 57 => "[$-411]ge.m.d",
        28 | 29 | 52 | 53 | 54 | 58 => "[$-411]ggge\"年\"m\"月\"d\"日\"",
        30 => "m/d/yy",
        31 => "yyyy\"年\"m\"月\"d\"日\"",
        32 => "h\"時\"mm\"分\"",
        33 => "h\"時\"mm\"分\"ss\"秒\"",
        34 => "yyyy\"年\"m\"月\"",
        35 => "m\"月\"d\"日\"",
        37 => "#,##0 ;(#,##0)",
        38 => "#,##0 ;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        41 => "_ * #,##0_ ;_ * \\-#,##0_ ;_ * \"-\"_ ;_ @_ ",
        42 => "_ \"¥\"* #,##0_ ;_ \"¥\"* \\-#,##0_ ;_ \"¥\"* \"-\"_ ;_ @_ ",
        43 => "_ * #,##0.00_ ;_ * \\-#,##0.00_ ;_ * \"-\"??_ ;_ @_ ",
        44 => "_ \"¥\"* #,##0.00_ ;_ \"¥\"* \\-#,##0.00_ ;_ \"¥\"* \"-\"??_ ;_ @_ ",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        55 => "yyyy\"年\"m\"月\"",
        56 => "m\"月\"d\"日\"",
        _ => "General",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String),
    /// `_x`: a blank as wide as the char
    Space(char),
    /// `*x`: repeat char to fill the cell
    Fill(char),
}

#[derive(Clone, Debug, Default)]
pub struct Formatted {
    pub pieces: Vec<Piece>,
    pub color: Option<Color32>,
    /// true when the result came from the "General" format
    pub general: bool,
}

impl Formatted {
    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        for p in &self.pieces {
            match p {
                Piece::Text(t) => s.push_str(t),
                Piece::Space(_) => s.push(' '),
                Piece::Fill(_) => {}
            }
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Lit(String),
    Space(char),
    Fill(char),
    Color(Color32),
    Cond(String, f64),
    General,
    At,
    Digit(char), // 0 # ?
    Dot,
    Comma,
    Percent,
    Exp(char), // + or -
    Slash,
    Date(char, usize), // y m d h s e g a(=aaa) ; M = minute
    AmPm(bool),        // true: AM/PM, false: A/P
    Elapsed(char, usize),
    SubSec(usize),
}

fn named_color(s: &str) -> Option<Color32> {
    let s = s.to_ascii_lowercase();
    Some(match s.as_str() {
        "black" | "黒" => Color32::BLACK,
        "red" | "赤" => Color32::from_rgb(255, 0, 0),
        "green" | "緑" => Color32::from_rgb(0, 255, 0),
        "blue" | "青" => Color32::from_rgb(0, 0, 255),
        "yellow" | "黄" => Color32::from_rgb(255, 255, 0),
        "magenta" | "紫" => Color32::from_rgb(255, 0, 255),
        "cyan" | "水" => Color32::from_rgb(0, 255, 255),
        "white" | "白" => Color32::WHITE,
        _ => {
            let n: usize = s.strip_prefix("color")?.parse().ok()?;
            const PAL: [u32; 56] = [
                0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
                0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080,
                0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF,
                0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF,
                0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99,
                0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696,
                0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
            ];
            let v = *PAL.get(n.checked_sub(1)?)?;
            Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
    })
}

fn split_sections(code: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = code.chars().peekable();
    let mut in_q = false;
    let mut in_b = false;
    while let Some(c) = chars.next() {
        if c == '"' && !in_b {
            in_q = !in_q;
        } else if c == '[' && !in_q {
            in_b = true;
        } else if c == ']' && !in_q {
            in_b = false;
        } else if c == '\\' && !in_q && !in_b {
            out.last_mut().unwrap().push(c);
            if let Some(n) = chars.next() {
                out.last_mut().unwrap().push(n);
            }
            continue;
        } else if c == ';' && !in_q && !in_b {
            out.push(String::new());
            continue;
        }
        out.last_mut().unwrap().push(c);
    }
    out
}

fn tokenize(sec: &str) -> Vec<Tok> {
    let ch: Vec<char> = sec.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    let lower = |c: char| c.to_ascii_lowercase();
    while i < ch.len() {
        let c = ch[i];
        match c {
            '"' => {
                let mut s = String::new();
                i += 1;
                while i < ch.len() && ch[i] != '"' {
                    s.push(ch[i]);
                    i += 1;
                }
                toks.push(Tok::Lit(s));
                i += 1;
            }
            '\\' => {
                if i + 1 < ch.len() {
                    toks.push(Tok::Lit(ch[i + 1].to_string()));
                }
                i += 2;
            }
            '_' => {
                if i + 1 < ch.len() {
                    toks.push(Tok::Space(ch[i + 1]));
                }
                i += 2;
            }
            '*' => {
                if i + 1 < ch.len() {
                    toks.push(Tok::Fill(ch[i + 1]));
                }
                i += 2;
            }
            '[' => {
                let end = ch[i..].iter().position(|&x| x == ']').map(|p| i + p).unwrap_or(ch.len());
                let inner: String = ch[i + 1..end.min(ch.len())].iter().collect();
                i = end + 1;
                let il = inner.to_ascii_lowercase();
                if let Some(rest) = inner.strip_prefix('$') {
                    // [$¥-411] currency or [$-411] locale
                    let sym = rest.split('-').next().unwrap_or("");
                    if !sym.is_empty() {
                        toks.push(Tok::Lit(sym.to_string()));
                    }
                } else if !il.is_empty() && il.chars().all(|x| x == 'h') {
                    toks.push(Tok::Elapsed('h', il.len()));
                } else if !il.is_empty() && il.chars().all(|x| x == 'm') {
                    toks.push(Tok::Elapsed('m', il.len()));
                } else if !il.is_empty() && il.chars().all(|x| x == 's') {
                    toks.push(Tok::Elapsed('s', il.len()));
                } else if inner.starts_with(['<', '>', '=']) {
                    let op_len = inner.chars().take_while(|c| "<>=".contains(*c)).count();
                    let op = inner[..op_len].to_string();
                    let v = inner[op_len..].trim().parse().unwrap_or(0.0);
                    toks.push(Tok::Cond(op, v));
                } else if let Some(col) = named_color(&inner) {
                    toks.push(Tok::Color(col));
                }
                // other bracket codes (DBNum etc.) ignored
            }
            '@' => {
                toks.push(Tok::At);
                i += 1;
            }
            '0' | '#' | '?' => {
                toks.push(Tok::Digit(c));
                i += 1;
            }
            '.' => {
                // sub-seconds after s/ss
                let after_sec = matches!(
                    toks.iter().rev().find(|t| !matches!(t, Tok::Lit(_))),
                    Some(Tok::Date('s', _)) | Some(Tok::Elapsed('s', _))
                );
                if after_sec && i + 1 < ch.len() && ch[i + 1] == '0' {
                    let mut n = 0;
                    i += 1;
                    while i < ch.len() && ch[i] == '0' {
                        n += 1;
                        i += 1;
                    }
                    toks.push(Tok::SubSec(n));
                } else {
                    toks.push(Tok::Dot);
                    i += 1;
                }
            }
            ',' => {
                toks.push(Tok::Comma);
                i += 1;
            }
            '%' => {
                toks.push(Tok::Percent);
                i += 1;
            }
            '/' => {
                let is_frac = toks.iter().any(|t| matches!(t, Tok::Digit(_)))
                    && !toks.iter().any(|t| matches!(t, Tok::Date(..)));
                toks.push(if is_frac { Tok::Slash } else { Tok::Lit("/".into()) });
                i += 1;
            }
            'E' | 'e'
                if i + 1 < ch.len()
                    && (ch[i + 1] == '+' || ch[i + 1] == '-')
                    && toks.iter().any(|t| matches!(t, Tok::Digit(_))) =>
            {
                toks.push(Tok::Exp(ch[i + 1]));
                i += 2;
            }
            _ => {
                let rest: String = ch[i..].iter().collect();
                let rl = rest.to_ascii_lowercase();
                if rl.starts_with("general") {
                    toks.push(Tok::General);
                    i += 7;
                } else if rl.starts_with("am/pm") {
                    toks.push(Tok::AmPm(true));
                    i += 5;
                } else if rl.starts_with("a/p") {
                    toks.push(Tok::AmPm(false));
                    i += 3;
                } else if matches!(lower(c), 'y' | 'm' | 'd' | 'h' | 's' | 'e' | 'g' | 'a')
                    && !(lower(c) == 'a' && !rl.starts_with("aaa"))
                {
                    let l = lower(c);
                    let mut n = 0;
                    while i < ch.len() && lower(ch[i]) == l {
                        n += 1;
                        i += 1;
                    }
                    toks.push(Tok::Date(l, n));
                } else {
                    toks.push(Tok::Lit(c.to_string()));
                    i += 1;
                }
            }
        }
    }
    // disambiguate minutes
    let date_idx: Vec<usize> = toks
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t, Tok::Date(..) | Tok::Elapsed(..)))
        .map(|(i, _)| i)
        .collect();
    for (k, &i) in date_idx.iter().enumerate() {
        if let Tok::Date('m', n) = toks[i] {
            if n > 2 {
                continue;
            }
            let prev_h = k > 0 && matches!(toks[date_idx[k - 1]], Tok::Date('h', _) | Tok::Elapsed('h', _));
            let next_s = k + 1 < date_idx.len()
                && matches!(toks[date_idx[k + 1]], Tok::Date('s', _) | Tok::Elapsed('s', _));
            if prev_h || next_s {
                toks[i] = Tok::Date('M', n);
            }
        }
    }
    toks
}

fn cond_match(op: &str, a: f64, b: f64) -> bool {
    match op {
        "<" => a < b,
        "<=" | "=<" => a <= b,
        ">" => a > b,
        ">=" | "=>" => a >= b,
        "=" => a == b,
        "<>" => a != b,
        _ => false,
    }
}

/// Format a number. `width_chars` is unused; shrinking is done by the renderer.
pub fn format_number(v: f64, code: &str, date1904: bool) -> Formatted {
    let secs = split_sections(code);
    let toks: Vec<Vec<Tok>> = secs.iter().map(|s| tokenize(s)).collect();
    let has_cond = toks.iter().any(|t| t.iter().any(|x| matches!(x, Tok::Cond(..))));
    // choose section
    let (idx, use_abs) = if has_cond {
        let mut chosen = None;
        for (i, t) in toks.iter().enumerate().take(2) {
            if let Some(Tok::Cond(op, b)) = t.iter().find(|x| matches!(x, Tok::Cond(..))) {
                if cond_match(op, v, *b) {
                    chosen = Some(i);
                    break;
                }
            }
        }
        match chosen {
            Some(i) => (i, i > 0 || v < 0.0 && toks[i].iter().any(|t| matches!(t, Tok::Cond(op, b) if op.starts_with('<') && *b <= 0.0))),
            None => {
                let i = if toks.len() > 2 { 2 } else { toks.len() - 1 };
                (i, false)
            }
        }
    } else if v < 0.0 && toks.len() >= 2 && !toks[1].is_empty() {
        (1, true)
    } else if v == 0.0 && toks.len() >= 3 {
        (2, false)
    } else {
        (0, false)
    };
    let sec = &toks[idx.min(toks.len() - 1)];
    let mut f = Formatted::default();
    for t in sec {
        if let Tok::Color(c) = t {
            f.color = Some(*c);
        }
    }
    let val = if use_abs { v.abs() } else { v };
    let is_date = sec.iter().any(|t| matches!(t, Tok::Date(..) | Tok::Elapsed(..) | Tok::AmPm(_)));
    let has_digits = sec.iter().any(|t| matches!(t, Tok::Digit(_)));
    if sec.iter().any(|t| matches!(t, Tok::General)) || (!is_date && !has_digits && sec.iter().all(|t| matches!(t, Tok::Color(_) | Tok::Cond(..)))) {
        // General (possibly with literals around it)
        f.general = true;
        let neg_handled = use_abs;
        for t in sec {
            match t {
                Tok::General => {
                    let x = if neg_handled { val } else { v };
                    f.pieces.push(Piece::Text(general(x, 11)));
                }
                Tok::Lit(s) => f.pieces.push(Piece::Text(s.clone())),
                Tok::Space(c) => f.pieces.push(Piece::Space(*c)),
                Tok::Fill(c) => f.pieces.push(Piece::Fill(*c)),
                _ => {}
            }
        }
        if f.pieces.is_empty() {
            f.pieces.push(Piece::Text(general(v, 11)));
        }
        return f;
    }
    if is_date {
        if val < 0.0 {
            f.pieces.push(Piece::Text("#".repeat(10)));
            return f;
        }
        format_date(val, sec, date1904, &mut f);
        return f;
    }
    let neg = !use_abs && val < 0.0 && !(has_cond);
    format_num(val.abs(), neg, sec, &mut f);
    f
}

pub fn format_text(s: &str, code: &str) -> Option<Formatted> {
    let secs = split_sections(code);
    let sec = if secs.len() >= 4 {
        tokenize(&secs[3])
    } else {
        let t = tokenize(&secs[0]);
        if !t.iter().any(|x| matches!(x, Tok::At)) {
            return None;
        }
        t
    };
    let mut f = Formatted::default();
    for t in &sec {
        match t {
            Tok::At => f.pieces.push(Piece::Text(s.to_string())),
            Tok::Lit(l) => f.pieces.push(Piece::Text(l.clone())),
            Tok::Space(c) => f.pieces.push(Piece::Space(*c)),
            Tok::Fill(c) => f.pieces.push(Piece::Fill(*c)),
            Tok::Color(c) => f.color = Some(*c),
            _ => {}
        }
    }
    if !sec.iter().any(|x| matches!(x, Tok::At)) && secs.len() >= 4 && f.pieces.is_empty() {
        f.pieces.push(Piece::Text(s.to_string()));
    }
    Some(f)
}

/// Excel "General" with at most `max_chars` characters.
pub fn general(v: f64, max_chars: usize) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return "#NUM!".into();
    }
    let a = v.abs();
    let sign = if v < 0.0 { "-" } else { "" };
    let avail = max_chars.saturating_sub(sign.len()).max(1);
    if (1e-4..1e11).contains(&a) || a.fract() == 0.0 && a < 1e11 {
        let int_len = if a >= 1.0 { (a.log10().floor() as usize) + 1 } else { 1 };
        if int_len <= avail {
            let dec = avail.saturating_sub(int_len + 1).min(30);
            let sig_ok = 15usize.saturating_sub(int_len);
            let (i, fr) = round_decimal(a, dec.min(sig_ok.max(0)));
            let fr = fr.trim_end_matches('0');
            if !(i == "0" && fr.is_empty()) || a < 0.5 * 10f64.powi(-(dec as i32)) {
                if fr.is_empty() {
                    if i == "0" && a != 0.0 && a < 1.0 {
                        // too small for available width: fall through to scientific
                    } else {
                        return format!("{sign}{i}");
                    }
                } else {
                    return format!("{sign}{i}.{fr}");
                }
            }
        }
    }
    // scientific
    let mut exp = a.log10().floor() as i32;
    let mut mant = a / 10f64.powi(exp);
    if mant >= 10.0 {
        mant /= 10.0;
        exp += 1;
    }
    let exp_s = format!("E{}{:02}", if exp < 0 { "-" } else { "+" }, exp.abs());
    let room = avail.saturating_sub(exp_s.len() + 2).min(14);
    let (mut i, fr) = round_decimal(mant, room);
    let mut fr = fr.trim_end_matches('0').to_string();
    let mut exp_s = exp_s;
    if i == "10" {
        i = "1".into();
        fr.clear();
        exp += 1;
        exp_s = format!("E{}{:02}", if exp < 0 { "-" } else { "+" }, exp.abs());
    }
    if fr.is_empty() {
        format!("{sign}{i}{exp_s}")
    } else {
        format!("{sign}{i}.{fr}{exp_s}")
    }
}

/// Round |v| half away from zero to `dec` decimals, using 15 significant digits first
/// like Excel. Returns (integer digits, fraction digits of length dec).
pub fn round_decimal(v: f64, dec: usize) -> (String, String) {
    let v = v.abs();
    if v == 0.0 || !v.is_finite() {
        return ("0".into(), "0".repeat(dec));
    }
    // 15 significant digits
    let s = format!("{:.14e}", v);
    let (m, e) = s.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap();
    let digits: Vec<u8> = m.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
    // value = 0.d1d2d3... * 10^(e+1)
    let point = e + 1; // number of integer digits (may be <= 0)
    let keep = point + dec as i32; // number of digits to keep
    let mut kept: Vec<u8>;
    if keep < 0 {
        return ("0".into(), "0".repeat(dec));
    }
    let keep = keep as usize;
    kept = digits.iter().cloned().take(keep).collect();
    while kept.len() < keep {
        kept.push(0);
    }
    let round_up = digits.get(keep).map(|d| *d >= 5).unwrap_or(false);
    let mut point = point;
    if round_up {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, 1);
                point += 1;
                break;
            }
            i -= 1;
            if kept[i] == 9 {
                kept[i] = 0;
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    // now kept has (point + dec) digits
    let to_s = |d: &[u8]| d.iter().map(|x| (x + b'0') as char).collect::<String>();
    let total = kept.len();
    let frac_start = total.saturating_sub(dec);
    let int_digits = if point <= 0 { String::new() } else { to_s(&kept[..frac_start]) };
    let mut frac = to_s(&kept[frac_start..]);
    while frac.len() < dec {
        frac.insert(0, '0');
    }
    let int_digits = int_digits.trim_start_matches('0').to_string();
    let int_digits = if int_digits.is_empty() { "0".into() } else { int_digits };
    (int_digits, frac)
}

fn format_num(v: f64, neg: bool, sec: &[Tok], f: &mut Formatted) {
    let mut v = v;
    let pct = sec.iter().filter(|t| matches!(t, Tok::Percent)).count();
    v *= 100f64.powi(pct as i32);

    // fraction?
    if let Some(slash) = sec.iter().position(|t| matches!(t, Tok::Slash)) {
        format_fraction(v, neg, sec, slash, f);
        return;
    }

    let exp_pos = sec.iter().position(|t| matches!(t, Tok::Exp(_)));
    let mant_end = exp_pos.unwrap_or(sec.len());
    let dot_pos = sec[..mant_end].iter().position(|t| matches!(t, Tok::Dot));
    let int_end = dot_pos.unwrap_or(mant_end);

    // scaling commas: commas directly after last digit placeholder of the mantissa
    let last_digit = sec[..mant_end].iter().rposition(|t| matches!(t, Tok::Digit(_)));
    let mut scale_commas = 0;
    let mut skip = std::collections::HashSet::new();
    if let Some(ld) = last_digit {
        let mut j = ld + 1;
        while j < mant_end && matches!(sec[j], Tok::Comma) {
            scale_commas += 1;
            skip.insert(j);
            j += 1;
        }
        // also commas directly before '.' after integer digits
        if let Some(dp) = dot_pos {
            let mut j = dp;
            while j > 0 && matches!(sec[j - 1], Tok::Comma) {
                if !skip.contains(&(j - 1)) {
                    scale_commas += 1;
                    skip.insert(j - 1);
                }
                j -= 1;
            }
        }
    }
    v /= 1000f64.powi(scale_commas);
    let thousands = sec[..int_end]
        .iter()
        .enumerate()
        .any(|(i, t)| matches!(t, Tok::Comma) && !skip.contains(&i));

    let int_ph: Vec<usize> = (0..int_end).filter(|&i| matches!(sec[i], Tok::Digit(_))).collect();
    let dec_ph: Vec<usize> = (int_end..mant_end).filter(|&i| matches!(sec[i], Tok::Digit(_))).collect();
    let n_dec = dec_ph.len();

    let mut exponent = 0i32;
    if exp_pos.is_some() && v != 0.0 {
        let n_int = int_ph.len().max(1) as i32;
        let e = v.log10().floor() as i32;
        let has_hash = int_ph.iter().any(|&i| sec[i] == Tok::Digit('#'));
        exponent = if n_int > 1 && has_hash {
            e.div_euclid(n_int) * n_int
        } else {
            e - (n_int - 1)
        };
        v /= 10f64.powi(exponent);
        // rounding may push mantissa up
        let (i, _) = round_decimal(v, n_dec);
        if i.len() as i32 > n_int && !(n_int > 1 && has_hash) {
            exponent += 1;
            v /= 10.0;
        }
    }

    let (int_digits, frac_digits) = round_decimal(v, n_dec);
    let int_digits = if int_digits == "0" { String::new() } else { int_digits };

    let mut out: Vec<Piece> = Vec::new();
    let mut push = |out: &mut Vec<Piece>, s: String| {
        if let Some(Piece::Text(t)) = out.last_mut() {
            t.push_str(&s);
        } else {
            out.push(Piece::Text(s));
        }
    };
    if neg && (int_digits.chars().any(|c| c != '0') || frac_digits.chars().any(|c| c != '0')) {
        push(&mut out, "-".into());
    }

    // Integer part rendering
    let mut int_text: Vec<String> = vec![String::new(); int_end]; // per token output
    if thousands {
        let min_zero = int_ph
            .iter()
            .skip_while(|&&i| sec[i] != Tok::Digit('0'))
            .count();
        let mut d = int_digits.clone();
        while d.len() < min_zero {
            d.insert(0, '0');
        }
        let mut grouped = String::new();
        for (k, ch) in d.chars().enumerate() {
            if k > 0 && (d.len() - k) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(ch);
        }
        // '?' padding
        let q = int_ph.iter().filter(|&&i| sec[i] == Tok::Digit('?')).count();
        while grouped.chars().count() < q {
            grouped.insert(0, ' ');
        }
        if let Some(&first) = int_ph.first() {
            int_text[first] = grouped;
        }
    } else {
        let digits: Vec<char> = int_digits.chars().collect();
        let mut di = digits.len();
        for (k, &ti) in int_ph.iter().enumerate().rev() {
            let ph = if let Tok::Digit(c) = sec[ti] { c } else { '0' };
            let mut s = String::new();
            if di > 0 {
                if k == 0 {
                    s = digits[..di].iter().collect();
                    di = 0;
                } else {
                    di -= 1;
                    s.push(digits[di]);
                }
            } else {
                match ph {
                    '0' => s.push('0'),
                    '?' => s.push(' '),
                    _ => {}
                }
            }
            int_text[ti] = s;
        }
        if int_ph.is_empty() && !int_digits.is_empty() {
            // no integer placeholders: emit digits before decimal point/first token
            let pos = dot_pos.unwrap_or(0);
            if pos < int_text.len() {
                int_text[pos] = int_digits.clone();
            } else {
                push(&mut out, int_digits.clone());
            }
        }
    }

    // Decimal digits
    let frac: Vec<char> = frac_digits.chars().collect();
    let mut dec_text: Vec<String> = vec![String::new(); n_dec];
    let mut last_needed = 0;
    for (k, &ti) in dec_ph.iter().enumerate() {
        let ph = if let Tok::Digit(c) = sec[ti] { c } else { '0' };
        if ph != '#' || frac[k] != '0' {
            if ph != '?' || frac[k] != '0' {
                last_needed = k + 1;
            }
        }
        if ph == '0' {
            last_needed = last_needed.max(k + 1);
        }
    }
    for (k, &ti) in dec_ph.iter().enumerate() {
        let ph = if let Tok::Digit(c) = sec[ti] { c } else { '0' };
        dec_text[k] = if k < last_needed {
            frac[k].to_string()
        } else if ph == '?' {
            " ".into()
        } else {
            String::new()
        };
    }

    let mut dk = 0;
    for (i, t) in sec.iter().enumerate() {
        match t {
            Tok::Digit(_) if i < int_end => {
                let s = std::mem::take(&mut int_text[i]);
                if !s.is_empty() {
                    push(&mut out, s);
                }
            }
            Tok::Digit(_) if i < mant_end => {
                let s = std::mem::take(&mut dec_text[dk]);
                dk += 1;
                if !s.is_empty() {
                    push(&mut out, s);
                }
            }
            Tok::Digit(c) => {
                // exponent digits handled at Exp
                let _ = c;
            }
            Tok::Dot => {
                if !int_text.get(i).map(|s| s.is_empty()).unwrap_or(true) {
                    let s = std::mem::take(&mut int_text[i]);
                    push(&mut out, s);
                }
                push(&mut out, ".".into());
            }
            Tok::Comma => {
                if thousands || skip.contains(&i) {
                } else {
                    push(&mut out, ",".into());
                }
            }
            Tok::Percent => push(&mut out, "%".into()),
            Tok::Exp(sign) => {
                let n = sec[i + 1..].iter().filter(|t| matches!(t, Tok::Digit(_))).count().max(1);
                let s = if exponent < 0 {
                    "-"
                } else if *sign == '+' {
                    "+"
                } else {
                    ""
                };
                push(&mut out, format!("E{}{:0width$}", s, exponent.abs(), width = n));
            }
            Tok::Lit(s) => push(&mut out, s.clone()),
            Tok::Space(c) => out.push(Piece::Space(*c)),
            Tok::Fill(c) => out.push(Piece::Fill(*c)),
            Tok::At => {}
            Tok::Date(c, n) => push(&mut out, c.to_string().repeat(*n)),
            _ => {}
        }
    }
    f.pieces = out;
}

fn format_fraction(v: f64, neg: bool, sec: &[Tok], slash: usize, f: &mut Formatted) {
    // numerator placeholders: digits immediately before slash
    let mut num_start = slash;
    while num_start > 0 && matches!(sec[num_start - 1], Tok::Digit(_)) {
        num_start -= 1;
    }
    let has_int = sec[..num_start].iter().any(|t| matches!(t, Tok::Digit(_)));
    // denominator
    let den_toks: Vec<&Tok> = sec[slash + 1..].iter().take_while(|t| matches!(t, Tok::Digit(_) | Tok::Lit(_))).collect();
    let fixed_den: Option<u64> = {
        let s: String = den_toks
            .iter()
            .map_while(|t| if let Tok::Lit(l) = t { Some(l.clone()) } else { None })
            .collect();
        s.trim().parse().ok().filter(|_| !den_toks.iter().any(|t| matches!(t, Tok::Digit(_))))
    };
    let den_digits = den_toks.iter().filter(|t| matches!(t, Tok::Digit(_))).count().max(1);
    let (ip, fp) = if has_int { (v.trunc(), v.fract()) } else { (0.0, v) };
    let (mut n, d) = if let Some(d) = fixed_den {
        ((fp * d as f64).round() as u64, d)
    } else {
        let maxd = 10u64.pow(den_digits as u32) - 1;
        best_rational(fp, maxd)
    };
    let mut ip = ip as u64;
    if has_int && n == d && d > 0 {
        ip += 1;
        n = 0;
    }
    let mut s = String::new();
    if neg && (ip > 0 || n > 0) {
        s.push('-');
    }
    for t in &sec[..num_start] {
        match t {
            Tok::Digit(_) => {}
            Tok::Lit(l) => s.push_str(l),
            _ => {}
        }
    }
    let first_int = sec[..num_start].iter().position(|t| matches!(t, Tok::Digit(_)));
    // rebuild: literals before first int digit, int, then literals between
    let mut out = String::new();
    if neg && (ip > 0 || n > 0) {
        out.push('-');
    }
    let mut int_done = false;
    for (i, t) in sec[..num_start].iter().enumerate() {
        match t {
            Tok::Digit(_) if !int_done => {
                int_done = true;
                if ip > 0 || n == 0 {
                    out.push_str(&ip.to_string());
                }
                let _ = first_int;
                let _ = i;
            }
            Tok::Digit(_) => {}
            Tok::Lit(l) => {
                if n == 0 && int_done {
                    out.push_str(&" ".repeat(l.chars().count()));
                } else {
                    out.push_str(l)
                }
            }
            _ => {}
        }
    }
    if n == 0 && has_int {
        // blank out fraction part
        let w = (slash - num_start) + 1 + den_digits;
        out.push_str(&" ".repeat(w));
    } else {
        let nw = slash - num_start;
        out.push_str(&format!("{:>w$}/{:<dw$}", n, d, w = nw, dw = den_digits));
    }
    let _ = s;
    // trailing literals after denominator
    let after = slash + 1 + den_toks.len();
    for t in sec.iter().skip(after) {
        if let Tok::Lit(l) = t {
            out.push_str(l);
        }
    }
    f.pieces = vec![Piece::Text(out)];
}

fn best_rational(x: f64, maxd: u64) -> (u64, u64) {
    let mut best = (x.round() as u64, 1u64);
    let mut best_err = (x - best.0 as f64).abs();
    for d in 1..=maxd.max(1) {
        let n = (x * d as f64).round();
        let err = (x - n / d as f64).abs();
        if err < best_err - 1e-12 {
            best = (n as u64, d);
            best_err = err;
            if err < 1e-12 {
                break;
            }
        }
    }
    best
}

// ---------------------------------------------------------------- dates

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// (year, month, day, weekday 0=Sunday)
pub fn serial_to_date(serial: i64, date1904: bool) -> (i64, u32, u32, u32) {
    let serial = if date1904 { serial + 1462 } else { serial };
    if !date1904 || serial >= 61 {
        if serial == 60 {
            return (1900, 2, 29, 3);
        }
        if serial == 0 {
            return (1900, 1, 0, 6);
        }
    }
    let unix_days = if serial < 60 { serial - 25568 } else { serial - 25569 };
    let (y, m, d) = civil_from_days(unix_days);
    let wd = (unix_days + 4).rem_euclid(7) as u32; // 1970-01-01 was Thursday
    let wd = if serial < 60 { (wd + 6) % 7 } else { wd }; // Excel's 1900 quirk
    (y, m, d, wd)
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const DAYS_JA: [&str; 7] = ["日", "月", "火", "水", "木", "金", "土"];

fn era(y: i64, m: u32, d: u32) -> (&'static str, &'static str, &'static str, i64) {
    let key = y * 10000 + m as i64 * 100 + d as i64;
    if key >= 20190501 {
        ("R", "令", "令和", y - 2018)
    } else if key >= 19890108 {
        ("H", "平", "平成", y - 1988)
    } else if key >= 19261225 {
        ("S", "昭", "昭和", y - 1925)
    } else if key >= 19120730 {
        ("T", "大", "大正", y - 1911)
    } else {
        ("M", "明", "明治", y - 1867)
    }
}

fn format_date(v: f64, sec: &[Tok], date1904: bool, f: &mut Formatted) {
    let subsec = sec.iter().find_map(|t| if let Tok::SubSec(n) = t { Some(*n) } else { None }).unwrap_or(0);
    let has_ampm = sec.iter().any(|t| matches!(t, Tok::AmPm(_)));
    // round to the displayed precision
    let unit = 86400.0 * 10f64.powi(subsec as i32);
    let total = (v * unit).round();
    let days = (total / unit).floor() as i64;
    let rem = total - days as f64 * unit; // in units
    let secs_total = (rem / 10f64.powi(subsec as i32)).floor() as i64;
    let sub = rem as i64 % 10i64.pow(subsec as u32);
    let (h, mi, s) = (secs_total / 3600, (secs_total / 60) % 60, secs_total % 60);
    let (y, mo, d, wd) = serial_to_date(days, date1904);
    let total_secs_all = days * 86400 + secs_total;

    let mut out = String::new();
    let mut pieces = Vec::new();
    let flush = |out: &mut String, pieces: &mut Vec<Piece>| {
        if !out.is_empty() {
            pieces.push(Piece::Text(std::mem::take(out)));
        }
    };
    for t in sec {
        match t {
            Tok::Date('y', n) => {
                if *n <= 2 {
                    out.push_str(&format!("{:02}", y.rem_euclid(100)))
                } else {
                    out.push_str(&format!("{:04}", y))
                }
            }
            Tok::Date('m', n) => match n {
                1 => out.push_str(&mo.to_string()),
                2 => out.push_str(&format!("{:02}", mo)),
                3 => out.push_str(&MONTHS[(mo - 1) as usize][..3]),
                5 => out.push_str(&MONTHS[(mo - 1) as usize][..1]),
                _ => out.push_str(MONTHS[(mo - 1) as usize]),
            },
            Tok::Date('M', n) => {
                if *n == 1 {
                    out.push_str(&mi.to_string())
                } else {
                    out.push_str(&format!("{:02}", mi))
                }
            }
            Tok::Date('d', n) => match n {
                1 => out.push_str(&d.to_string()),
                2 => out.push_str(&format!("{:02}", d)),
                3 => out.push_str(&DAYS[wd as usize][..3]),
                _ => out.push_str(DAYS[wd as usize]),
            },
            Tok::Date('a', n) => {
                if *n >= 4 {
                    out.push_str(DAYS_JA[wd as usize]);
                    out.push_str("曜日");
                } else {
                    out.push_str(DAYS_JA[wd as usize]);
                }
            }
            Tok::Date('h', n) => {
                let hh = if has_ampm {
                    let x = h % 12;
                    if x == 0 { 12 } else { x }
                } else {
                    h
                };
                if *n == 1 {
                    out.push_str(&hh.to_string())
                } else {
                    out.push_str(&format!("{:02}", hh))
                }
            }
            Tok::Date('s', n) => {
                if *n == 1 {
                    out.push_str(&s.to_string())
                } else {
                    out.push_str(&format!("{:02}", s))
                }
            }
            Tok::Date('e', n) => {
                let (_, _, _, ey) = era(y, mo, d);
                if *n >= 2 {
                    out.push_str(&format!("{:02}", ey))
                } else {
                    out.push_str(&ey.to_string())
                }
            }
            Tok::Date('g', n) => {
                let (a, b, c, _) = era(y, mo, d);
                out.push_str(match n {
                    1 => a,
                    2 => b,
                    _ => c,
                });
            }
            Tok::Date(c, n) => out.push_str(&c.to_string().repeat(*n)),
            Tok::Elapsed(c, n) => {
                let val = match c {
                    'h' => total_secs_all / 3600,
                    'm' => total_secs_all / 60,
                    _ => total_secs_all,
                };
                out.push_str(&format!("{:0w$}", val, w = *n));
            }
            Tok::SubSec(n) => out.push_str(&format!(".{:0w$}", sub, w = *n)),
            Tok::AmPm(full) => {
                let pm = h >= 12;
                out.push_str(match (full, pm) {
                    (true, false) => "AM",
                    (true, true) => "PM",
                    (false, false) => "A",
                    (false, true) => "P",
                });
            }
            Tok::Lit(s) => out.push_str(s),
            Tok::Dot => out.push('.'),
            Tok::Comma => out.push(','),
            Tok::Percent => out.push('%'),
            Tok::Digit(c) => out.push(*c),
            Tok::Slash => out.push('/'),
            Tok::Space(c) => {
                flush(&mut out, &mut pieces);
                pieces.push(Piece::Space(*c));
            }
            Tok::Fill(c) => {
                flush(&mut out, &mut pieces);
                pieces.push(Piece::Fill(*c));
            }
            _ => {}
        }
    }
    flush(&mut out, &mut pieces);
    f.pieces = pieces;
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fmt(v: f64, c: &str) -> String {
        format_number(v, c, false).plain_text()
    }
    #[test]
    fn numbers() {
        assert_eq!(fmt(1234.567, "General"), "1234.567");
        assert_eq!(fmt(1.0 / 3.0, "General"), "0.333333333");
        assert_eq!(fmt(123456789012.0, "General"), "1.23457E+11");
        assert_eq!(fmt(0.000012345, "General"), "1.2345E-05");
        assert_eq!(fmt(0.0001, "General"), "0.0001");
        assert_eq!(fmt(1234567.891, "#,##0"), "1,234,568");
        assert_eq!(fmt(-1234.5, "#,##0.00"), "-1,234.50");
        assert_eq!(fmt(1.005, "0.00"), "1.01");
        assert_eq!(fmt(0.256, "0.0%"), "25.6%");
        assert_eq!(fmt(12345.0, "0.00E+00"), "1.23E+04");
        assert_eq!(fmt(-5.0, "#,##0;[Red]-#,##0"), "-5");
        assert_eq!(fmt(5.0, "000"), "005");
        assert_eq!(fmt(1234567.0, "000-0000"), "123-4567");
        assert_eq!(fmt(1500000.0, "#,##0,"), "1,500");
        assert_eq!(fmt(1.5, "#.##"), "1.5");
        assert_eq!(fmt(0.75, "# ?/?"), " 3/4");
        assert_eq!(fmt(3.5, "\"¥\"#,##0"), "¥4");
        assert_eq!(fmt(0.0, "_ * #,##0_ ;_ * \\-#,##0_ ;_ * \"-\"_ ;_ @_ "), " - ");
        assert_eq!(fmt(-1234.0, "_ * #,##0_ ;_ * \\-#,##0_ ;_ * \"-\"_ ;_ @_ "), " -1,234 ");
    }
    #[test]
    fn dates() {
        assert_eq!(fmt(45000.0, "yyyy/m/d"), "2023/3/15");
        assert_eq!(fmt(45000.75, "yyyy-mm-dd hh:mm:ss"), "2023-03-15 18:00:00");
        assert_eq!(fmt(45000.0, "yyyy\"年\"m\"月\"d\"日\"(aaa)"), "2023年3月15日(水)");
        assert_eq!(fmt(45000.0, "[$-411]ggge\"年\"m\"月\"d\"日\""), "令和5年3月15日");
        assert_eq!(fmt(1.5, "[h]:mm"), "36:00");
        assert_eq!(fmt(0.5, "h:mm AM/PM"), "12:00 PM");
        assert_eq!(fmt(45000.0, "d-mmm-yy"), "15-Mar-23");
        assert_eq!(fmt(60.0, "yyyy/m/d"), "1900/2/29");
        assert_eq!(fmt(1.0, "yyyy/m/d"), "1900/1/1");
    }
}
