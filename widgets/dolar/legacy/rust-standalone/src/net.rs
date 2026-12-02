//! Descargas HTTPS con WinHTTP (viene con Windows: sin OpenSSL ni dependencias en C).

use std::collections::HashMap;
use std::ffi::c_void;

use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::util::Date;

/// GET https://{host}{path} -> (status, cuerpo)
pub fn get(host: &str, path: &str) -> Option<(u32, String)> {
    unsafe {
        let session = WinHttpOpen(w!("DolarWidget/1.0"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(session, 10_000, 10_000, 10_000, 15_000);
        let result = (|| {
            let connect = WinHttpConnect(session, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0);
            if connect.is_null() {
                return None;
            }
            let req = WinHttpOpenRequest(
                connect,
                w!("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            );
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

/// Cotizaciones actuales: casa -> (compra, venta)
pub fn fetch_now() -> Option<HashMap<String, (f64, f64)>> {
    let (status, body) = get("dolarapi.com", "/v1/dolares")?;
    if status != 200 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let mut map = HashMap::new();
    for item in v.as_array()? {
        if let (Some(casa), Some(c), Some(vta)) = (item["casa"].as_str(), item["compra"].as_f64(), item["venta"].as_f64()) {
            map.insert(casa.to_string(), (c, vta));
        }
    }
    if map.is_empty() { None } else { Some(map) }
}

/// Cierre del dia habil anterior de cada casa (api.argentinadatos.com): casa -> (venta, fecha)
pub fn fetch_previous(casas: &[&str], today: Date) -> HashMap<String, (f64, Date)> {
    let mut map = HashMap::new();
    for casa in casas {
        for back in 1..=7 {
            // salta fines de semana y feriados
            let d = today.add_days(-back);
            let path = format!("/v1/cotizaciones/dolares/{}/{:04}/{:02}/{:02}", casa, d.y, d.m, d.d);
            match get("api.argentinadatos.com", &path) {
                Some((200, body)) => {
                    if let Some(v) = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["venta"].as_f64()) {
                        map.insert(casa.to_string(), (v, d));
                    }
                    break;
                }
                Some((404, _)) => continue,
                _ => break, // sin conexion u otro error: no seguir probando
            }
        }
    }
    map
}
