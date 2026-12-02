//! Descargas HTTPS con WinHTTP (viene con Windows: sin OpenSSL ni dependencias en C).

use std::ffi::c_void;

use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

/// GET https://{host}{path} -> (status HTTP, cuerpo). `None` si no hubo conexion.
pub fn get(host: &str, path: &str) -> Option<(u32, String)> {
    unsafe {
        let session = WinHttpOpen(w!("Mate/1.0"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(session, 10_000, 10_000, 10_000, 15_000);
        let result = (|| {
            let connect = WinHttpConnect(session, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0);
            if connect.is_null() {
                return None;
            }
            let req = WinHttpOpenRequest(connect, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
            let out = if req.is_null() {
                None
            } else {
                let r = (|| {
                    WinHttpSendRequest(req, None, None, 0, 0, 0).ok()?;
                    WinHttpReceiveResponse(req, std::ptr::null_mut()).ok()?;
                    let mut status: u32 = 0;
                    let mut size = 4u32;
                    WinHttpQueryHeaders(
                        req,
                        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                        PCWSTR::null(),
                        Some(&mut status as *mut u32 as *mut c_void),
                        &mut size,
                        std::ptr::null_mut(),
                    )
                    .ok()?;
                    let mut body = Vec::new();
                    loop {
                        let mut avail = 0u32;
                        WinHttpQueryDataAvailable(req, &mut avail).ok()?;
                        if avail == 0 {
                            break;
                        }
                        let mut buf = vec![0u8; avail as usize];
                        let mut read = 0u32;
                        WinHttpReadData(req, buf.as_mut_ptr() as *mut c_void, avail, &mut read).ok()?;
                        if read == 0 {
                            break;
                        }
                        body.extend_from_slice(&buf[..read as usize]);
                    }
                    Some((status, String::from_utf8_lossy(&body).into_owned()))
                })();
                let _ = WinHttpCloseHandle(req);
                r
            };
            let _ = WinHttpCloseHandle(connect);
            out
        })();
        let _ = WinHttpCloseHandle(session);
        result
    }
}

/// GET que solo devuelve el cuerpo si la respuesta fue 200.
pub fn get_ok(host: &str, path: &str) -> Option<String> {
    match get(host, path) {
        Some((200, body)) => Some(body),
        _ => None,
    }
}
