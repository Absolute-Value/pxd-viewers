//! HTTPS GET without bundling a TLS stack: WinHTTP on Windows (part of the OS), curl elsewhere.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const USER_AGENT: &str = "pxd-viewers-update";

static LAST_OK: AtomicBool = AtomicBool::new(false);

/// Whether the last request got an HTTP 200 (so "no update" is a real answer, not a network error).
pub fn last_request_ok() -> bool {
    LAST_OK.load(Ordering::Relaxed)
}

pub fn get_text(url: &str) -> Option<String> {
    let mut body = Vec::new();
    let ok = fetch(url, &mut |chunk| {
        body.extend_from_slice(chunk);
        body.len() < 4 << 20 // a release response is a few kB; stop at 4 MB
    })
    .is_ok();
    LAST_OK.store(ok, Ordering::Relaxed);
    if ok { String::from_utf8(body).ok() } else { None }
}

pub fn download(url: &str, path: &Path) -> Result<(), String> {
    use std::io::Write;
    let mut f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut write_err = None;
    let r = fetch(url, &mut |chunk| match f.write_all(chunk) {
        Ok(()) => true,
        Err(e) => {
            write_err = Some(e.to_string());
            false
        }
    });
    if let Some(e) = write_err {
        return Err(format!("{}: {e}", path.display()));
    }
    r
}

#[cfg(not(windows))]
fn fetch(url: &str, sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), String> {
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "60", "-A", USER_AGENT, "-H", "Accept: application/vnd.github+json", url])
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    sink(&out.stdout);
    Ok(())
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn fetch(url: &str, sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), String> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let err = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());

    let rest = url.strip_prefix("https://").ok_or("https only")?;
    let (host, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
    // SAFETY: plain WinHTTP calls; every handle is closed by `Handle`, every string is NUL-terminated UTF-16.
    unsafe {
        let session = Handle(WinHttpOpen(wide(USER_AGENT).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if session.0.is_null() {
            return Err(err("WinHttpOpen"));
        }
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);
        let conn = Handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0));
        if conn.0.is_null() {
            return Err(err("WinHttpConnect"));
        }
        let req = Handle(WinHttpOpenRequest(conn.0, wide("GET").as_ptr(), wide(&path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return Err(err("WinHttpOpenRequest"));
        }
        let headers = wide("Accept: application/vnd.github+json\r\n");
        if WinHttpSendRequest(req.0, headers.as_ptr(), u32::MAX, null(), 0, 0, 0) == 0 {
            return Err(err("WinHttpSendRequest"));
        }
        if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
            return Err(err("WinHttpReceiveResponse"));
        }
        // redirects (to the download host) are followed by WinHTTP
        let mut status: u32 = 0;
        let mut len = 4u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut u32 as *mut c_void,
            &mut len,
            null_mut(),
        ) == 0
        {
            return Err(err("WinHttpQueryHeaders"));
        }
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n: u32 = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n) == 0 {
                return Err(err("WinHttpReadData"));
            }
            if n == 0 {
                return Ok(());
            }
            if !sink(&buf[..n as usize]) {
                return Err("中断しました".into());
            }
        }
    }
}

/// A DWORD from HKCU, else HKLM.
#[cfg(windows)]
pub fn registry_dword(key: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::*;
    let (k, n) = (wide(key), wide(name));
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut data: u32 = 0;
        let mut size = 4u32;
        // SAFETY: reads one DWORD into `data`.
        let r = unsafe {
            RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut data as *mut u32 as *mut _, &mut size)
        };
        if r == 0 {
            return Some(data);
        }
    }
    None
}
