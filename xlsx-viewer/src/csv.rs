//! CSV / TSV: text encoding, delimiter and RFC 4180 fields.

/// Bytes to text: UTF-8 (with or without BOM), UTF-16 with BOM (Excel's "Unicode text"),
/// otherwise Shift_JIS (CP932), the usual encoding of Japanese CSV files.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let u: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let u: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => shift_jis(bytes),
    }
}

/// CP932 with the Windows converter (no extra code in the exe).
#[cfg(windows)]
fn shift_jis(bytes: &[u8]) -> String {
    use windows_sys::Win32::Globalization::MultiByteToWideChar;
    if bytes.is_empty() || bytes.len() > i32::MAX as usize {
        return String::new();
    }
    // SAFETY: the first call sizes the buffer, the second fills exactly that many UTF-16 units.
    unsafe {
        let n = MultiByteToWideChar(932, 0, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0);
        if n <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut buf = vec![0u16; n as usize];
        MultiByteToWideChar(932, 0, bytes.as_ptr(), bytes.len() as i32, buf.as_mut_ptr(), n);
        String::from_utf16_lossy(&buf)
    }
}

#[cfg(not(windows))]
fn shift_jis(bytes: &[u8]) -> String {
    encoding_rs::SHIFT_JIS.decode(bytes).0.into_owned()
}

/// Tab for .tsv / .tab, or for a .csv / .txt whose first line has tabs but no commas.
pub fn delimiter(text: &str, ext: &str) -> char {
    if matches!(ext, "tsv" | "tab") {
        return '\t';
    }
    let first = text.lines().next().unwrap_or("");
    if first.contains('\t') && !first.contains(',') { '\t' } else { ',' }
}

/// Split into rows of fields: quoted fields may hold the delimiter, line breaks and "" for ".
pub fn parse(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false; // inside "..."
    let mut was_quoted = false; // this field started with a quote
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() && !was_quoted => {
                quoted = true;
                was_quoted = true;
            }
            c if c == delim => {
                row.push(std::mem::take(&mut field));
                was_quoted = false;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                was_quoted = false;
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() || was_quoted {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// A plain number as Excel would read it, except that leading zeros are kept as text
/// ("007", postal codes, phone numbers).
pub fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    let digits = t.strip_prefix('-').unwrap_or(t);
    let int = digits.split(['.', 'e', 'E']).next().unwrap_or("");
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) || (int.len() > 1 && int.starts_with('0')) {
        return None;
    }
    if !digits.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')) {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Digits with a leading zero ("007", "0600001"): an ID or code, not a number. A column holding
/// one of these is shown as text throughout, so its values line up the same way.
pub fn is_code(s: &str) -> bool {
    let t = s.trim();
    t.len() > 1 && t.starts_with('0') && t.bytes().all(|b| b.is_ascii_digit())
}

/// Display width in "characters" for column widths: full-width characters count as two.
pub fn text_width(s: &str) -> f64 {
    s.chars()
        .map(|c| {
            let u = c as u32;
            let wide = (0x1100..=0x115F).contains(&u)
                || (0x2E80..=0xA4CF).contains(&u)
                || (0xAC00..=0xD7A3).contains(&u)
                || (0xF900..=0xFAFF).contains(&u)
                || (0xFE30..=0xFE4F).contains(&u)
                || (0xFF00..=0xFF60).contains(&u)
                || (0xFFE0..=0xFFE6).contains(&u);
            if wide { 2.0 } else { 1.0 }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields() {
        let rows = parse("a,\"b,c\",\"say \"\"hi\"\"\"\r\n1,\"two\nlines\",\n\"\",x", ',');
        assert_eq!(rows, vec![
            vec!["a".to_string(), "b,c".into(), "say \"hi\"".into()],
            vec!["1".into(), "two\nlines".into(), "".into()],
            vec!["".into(), "x".into()],
        ]);
        assert_eq!(parse("a\tb\n", '\t'), vec![vec!["a".to_string(), "b".into()]]);
        assert!(parse("", ',').is_empty());
    }

    #[test]
    fn numbers() {
        assert_eq!(number("12"), Some(12.0));
        assert_eq!(number("-3.5"), Some(-3.5));
        assert_eq!(number("0.25"), Some(0.25));
        assert_eq!(number("1e3"), Some(1000.0));
        assert_eq!(number("0"), Some(0.0));
        assert_eq!(number("007"), None);
        assert_eq!(number("123-4567"), None);
        assert_eq!(number("1,234"), None);
        assert_eq!(number("abc"), None);
        assert_eq!(number(""), None);
        assert!(is_code("0600001") && is_code("007"));
        assert!(!is_code("0") && !is_code("1000005") && !is_code("0.5"));
    }

    #[test]
    fn encodings() {
        assert_eq!(decode("名前,値".as_bytes()), "名前,値");
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, b'a']), "a");
        // "名前" in Shift_JIS
        assert_eq!(decode(&[0x96, 0xBC, 0x91, 0x4F, b',', b'1']), "名前,1");
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("表\tx".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&utf16), "表\tx");
        assert_eq!(delimiter("a\tb\n", "csv"), '\t');
        assert_eq!(delimiter("a,b\n", "csv"), ',');
        assert_eq!(delimiter("a,b\n", "tsv"), '\t');
    }
}
