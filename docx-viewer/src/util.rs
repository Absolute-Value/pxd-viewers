//! Small helpers shared by the parser and the renderer.

use roxmltree::Node;

/// Attribute by local name, ignoring the namespace prefix (`w:val`, `r:id`, ...).
pub fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

/// First child element with the given local name.
pub fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

pub fn children<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

/// First descendant element with the given local name.
pub fn descendant<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.descendants().find(|c| c.is_element() && c.tag_name().name() == name)
}

pub fn name<'a>(n: Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

/// Twentieths of a point -> points.
pub fn tw(v: &str) -> Option<f32> {
    v.trim().parse::<f32>().ok().map(|x| x / 20.0)
}

/// English Metric Units -> points.
pub fn emu(v: &str) -> Option<f32> {
    v.trim().parse::<f64>().ok().map(|x| (x / 12700.0) as f32)
}

/// OOXML "on/off" properties: `<w:b/>`, `<w:b w:val="0"/>`, `<w:b w:val="false"/>` ...
pub fn on_off(n: Node) -> bool {
    !matches!(attr(n, "val"), Some("0") | Some("false") | Some("off") | Some("none"))
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            '\n' | '\r' => o.push(' '),
            _ => o.push(c),
        }
    }
    o
}

/// Format a number of points for CSS, trimming needless decimals.
pub fn pt(v: f32) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r == r.trunc() { format!("{}pt", r as i64) } else { format!("{r}pt") }
}

pub fn num(v: f32) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    format!("{r}")
}

/// Normalize a hex colour from OOXML. Returns None for "auto"/invalid.
pub fn color(v: &str) -> Option<String> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("auto") || v.is_empty() {
        return None;
    }
    if v.len() == 6 && v.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("#{v}"));
    }
    None
}

pub fn highlight_color(v: &str) -> Option<&'static str> {
    Some(match v {
        "yellow" => "#ffff00",
        "green" => "#00ff00",
        "cyan" => "#00ffff",
        "magenta" => "#ff00ff",
        "blue" => "#0000ff",
        "red" => "#ff0000",
        "darkBlue" => "#000080",
        "darkCyan" => "#008080",
        "darkGreen" => "#008000",
        "darkMagenta" => "#800080",
        "darkRed" => "#800000",
        "darkYellow" => "#808000",
        "darkGray" => "#808080",
        "lightGray" => "#c0c0c0",
        "black" => "#000000",
        "white" => "#ffffff",
        _ => return None,
    })
}

pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF |
        0xFF00..=0xFFEF | 0x20000..=0x2FFFF | 0x31F0..=0x31FF | 0xAC00..=0xD7AF)
}

/// Map private-use code points used with Symbol / Wingdings fonts to Unicode.
pub fn symbol_char(font: &str, code: u32) -> char {
    let c = if code >= 0xF000 { code - 0xF000 } else { code };
    let f = font.to_ascii_lowercase();
    if f.contains("wingdings") {
        let m = match c {
            0x6C => '●', 0x6E => '■', 0x6F => '□', 0x71 => '❑', 0x75 => '◆', 0x76 => '❖',
            0xA7 => '▪', 0xA8 => '◻', 0xD8 => '➢', 0xD7 => '➢', 0xE8 => '➔', 0xF0 => '⇨',
            0xFC => '✓', 0xFB => '✗', 0xFE => '☑', 0x9F => '•', 0x77 => '⬥', 0x70 => '■',
            0x4A => '☺', 0x2A => '✉', 0xA1 => '○', 0xA4 => '◉', 0x6D => '❍',
            _ => '•',
        };
        return m;
    }
    if f.contains("symbol") {
        return match c {
            0xB7 => '•', 0xA8 => '♦', 0xD8 => '¬', 0xAE => '→', 0xAC => '←', 0xB0 => '°',
            0xB1 => '±', 0xB4 => '×', 0xB8 => '÷', 0xA5 => '∞', 0xB3 => '≥', 0xA3 => '≤',
            0xB9 => '≠', 0x61 => 'α', 0x62 => 'β', 0x67 => 'γ', 0x64 => 'δ', 0x6D => 'μ',
            0x70 => 'π', 0x73 => 'σ', 0x57 => 'Ω', 0x2D => '−', 0xE0 => '◊',
            _ => char::from_u32(c).filter(|c| !c.is_control()).unwrap_or('•'),
        };
    }
    char::from_u32(code).unwrap_or('•')
}

pub fn roman(mut n: i64, upper: bool) -> String {
    if n <= 0 { return n.to_string(); }
    let t = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"),
             (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut s = String::new();
    for (v, r) in t { while n >= v { s.push_str(r); n -= v; } }
    if upper { s.to_uppercase() } else { s }
}

pub fn letters(n: i64, upper: bool) -> String {
    if n <= 0 { return n.to_string(); }
    let base = if upper { b'A' } else { b'a' };
    let ch = (base + ((n - 1) % 26) as u8) as char;
    std::iter::repeat_n(ch, ((n - 1) / 26 + 1) as usize).collect()
}

pub fn fullwidth_digits(n: i64) -> String {
    n.to_string().chars().map(|c| char::from_u32(c as u32 - '0' as u32 + 0xFF10).unwrap_or(c)).collect()
}

pub fn kanji_number(n: i64) -> String {
    const D: [&str; 10] = ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    if n <= 0 { return n.to_string(); }
    if n < 10 { return D[n as usize].into(); }
    if n < 100 {
        let (t, o) = (n / 10, n % 10);
        let mut s = String::new();
        if t > 1 { s.push_str(D[t as usize]); }
        s.push('十');
        if o > 0 { s.push_str(D[o as usize]); }
        return s;
    }
    n.to_string().chars().map(|c| D[(c as u8 - b'0') as usize]).collect()
}

pub fn format_number(n: i64, fmt: &str) -> String {
    // Absurd values (corrupt files) would make roman/letter numbers enormous.
    if !(0..=99_999).contains(&n) {
        return n.to_string();
    }
    match fmt {
        "decimal" | "" => n.to_string(),
        "decimalZero" => format!("{n:02}"),
        "upperRoman" => roman(n, true),
        "lowerRoman" => roman(n, false),
        "upperLetter" => letters(n, true),
        "lowerLetter" => letters(n, false),
        "decimalFullWidth" | "decimalFullWidth2" => fullwidth_digits(n),
        "decimalEnclosedCircle" | "decimalEnclosedCircleChinese" if (1..=20).contains(&n) =>
            char::from_u32(0x2460 + n as u32 - 1).unwrap().to_string(),
        "decimalEnclosedParen" if (1..=20).contains(&n) =>
            char::from_u32(0x2474 + n as u32 - 1).unwrap().to_string(),
        "decimalEnclosedFullstop" if (1..=20).contains(&n) =>
            char::from_u32(0x2488 + n as u32 - 1).unwrap().to_string(),
        "ideographDigital" | "japaneseCounting" | "ideographTraditional" | "chineseCounting"
        | "japaneseLegal" | "chineseCountingThousand" | "japaneseDigitalTenThousand" => {
            if fmt == "ideographTraditional" {
                const T: [&str; 10] = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
                if (1..=10).contains(&n) { return T[n as usize - 1].into(); }
            }
            kanji_number(n)
        }
        "aiueoFullWidth" | "aiueo" => {
            const A: &str = "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン";
            A.chars().nth(((n - 1).max(0) % 46) as usize).map(|c| c.to_string()).unwrap_or_default()
        }
        "iroha" | "irohaFullWidth" => {
            const I: &str = "イロハニホヘトチリヌルヲワカヨタレソツネナラムウヰノオクヤマケフコエテアサキユメミシヱヒモセス";
            I.chars().nth(((n - 1).max(0) % 47) as usize).map(|c| c.to_string()).unwrap_or_default()
        }
        "ordinal" => {
            let suf = match (n % 10, n % 100) { (1, x) if x != 11 => "st", (2, x) if x != 12 => "nd", (3, x) if x != 13 => "rd", _ => "th" };
            format!("{n}{suf}")
        }
        "none" => String::new(),
        _ => n.to_string(),
    }
}
