//! Utilidades: formato de numeros es-AR, fechas, configuracion y tema.

use std::path::PathBuf;

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::w;

/// Formatea con separador de miles "." y decimal "," (es-AR).
pub fn fmt_ars(v: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = match s.split_once('.') {
        Some((a, b)) => (a.to_string(), Some(b.to_string())),
        None => (s.clone(), None),
    };
    let mut out = String::new();
    let n = int.len();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    if let Some(f) = frac {
        out.push(',');
        out.push_str(&f);
    }
    if v < 0.0 { format!("-{out}") } else { out }
}

/// Fecha civil simple (sin zona horaria).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

impl Date {
    pub fn today() -> Date {
        let t = unsafe { GetLocalTime() };
        Date { y: t.wYear as i32, m: t.wMonth as u32, d: t.wDay as u32 }
    }

    // algoritmos de Howard Hinnant (days_from_civil / civil_from_days)
    fn to_days(self) -> i64 {
        let y = if self.m <= 2 { self.y - 1 } else { self.y } as i64;
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let m = self.m as i64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + self.d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    }

    fn from_days(z: i64) -> Date {
        let z = z + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let y = (yoe + era * 400) as i32 + if m <= 2 { 1 } else { 0 };
        Date { y, m, d }
    }

    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.to_days() + n)
    }

    pub fn ddmm(self) -> String {
        format!("{:02}/{:02}", self.d, self.m)
    }
}

pub fn now_hhmm() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

/// Windows usa tema claro en la barra de tareas?
pub fn light_theme() -> bool {
    let mut val: u32 = 0;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    r.is_ok() && val == 1
}

/// Configuracion compartida con las otras versiones (config.json al lado del .exe).
pub struct Config {
    pub bar_left: Option<f64>, // en pixeles logicos (DIP)
    pub rotate_seconds: u32,
    pub refresh_minutes: u32,
}

fn config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("config.json")))
        .unwrap_or_else(|| PathBuf::from("config.json"))
}

impl Config {
    pub fn load() -> Config {
        let mut c = Config { bar_left: None, rotate_seconds: 4, refresh_minutes: 5 };
        if let Ok(text) = std::fs::read_to_string(config_path()) {
            // tolera BOM (las versiones PowerShell lo escriben)
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')) {
                c.bar_left = v["BarLeft"].as_f64();
                if let Some(x) = v["RotateSeconds"].as_f64() { c.rotate_seconds = x.max(1.0) as u32; }
                if let Some(x) = v["RefreshMinutes"].as_f64() { c.refresh_minutes = x.max(1.0) as u32; }
            }
        }
        c
    }

    pub fn save(&self) {
        let mut s = String::from("{\r\n");
        if let Some(l) = self.bar_left {
            s += &format!("  \"BarLeft\": {},\r\n", (l * 100.0).round() / 100.0);
        }
        s += &format!("  \"RotateSeconds\": {},\r\n", self.rotate_seconds);
        s += &format!("  \"RefreshMinutes\": {}\r\n}}", self.refresh_minutes);
        let _ = std::fs::write(config_path(), s);
    }
}
