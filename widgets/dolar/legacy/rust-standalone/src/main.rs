//! Cotizacion del dolar en la barra de tareas de Windows (fuente: https://dolarapi.com).
//!
//! - En la barra rota entre Oficial, Blue y MEP, con la tendencia contra el cierre anterior.
//! - Click: abre/cierra el detalle. Arrastrar: mover. Click derecho: Actualizar / Salir.
//!
//! Version en Rust: Win32 puro (WinHTTP, Direct2D/DirectWrite por software, ventanas "layered").

#![windows_subsystem = "windows"]

mod gfx;
mod net;
mod util;

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{ABM_GETTASKBARPOS, APPBARDATA, SHAppBarMessage};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use gfx::{Gfx, Surface, fill_rect, fill_round, stroke_round};
use util::{Config, Date, fmt_ars, now_hhmm};

// ------------------------------------------------------------------ constantes

const WM_APP_DATA: u32 = WM_APP + 1;
const WM_APP_PREV: u32 = WM_APP + 2;
const WM_MOUSELEAVE: u32 = 0x02A3;

const T_ROTATE: usize = 1;
const T_DATA: usize = 2;
const T_TOPMOST: usize = 3;
const T_ANIM: usize = 4;

const BAR_W: f32 = 106.0;
const ANIM_MS: f32 = 350.0;

// casas que rotan en la barra / que aparecen en el detalle
const ROT: [(&str, &str); 3] = [("oficial", "Oficial"), ("blue", "Blue"), ("bolsa", "MEP")];
const DET: [(&str, &str); 6] = [
    ("oficial", "Oficial"),
    ("blue", "Blue"),
    ("bolsa", "MEP"),
    ("contadoconliqui", "CCL"),
    ("cripto", "Cripto"),
    ("tarjeta", "Tarjeta"),
];
const ROTATE_OPTIONS: [u32; 4] = [3, 5, 10, 30]; // segundos
const REFRESH_OPTIONS: [u32; 4] = [1, 5, 15, 30]; // minutos

// colores del panel (siempre oscuro)
const C_TEXT: u32 = 0xFFFFFF;
const C_HEADER: u32 = 0x8A8F98;
const C_NAME: u32 = 0xC9CDD4;
const C_BUY: u32 = 0xB8BCC4;
const C_UP: u32 = 0xF87171; // sube = rojo
const C_DOWN: u32 = 0x4ADE80; // baja = verde
const C_CHIP_ON_TEXT: u32 = 0x0B1A10;

const UP: &str = "\u{25B2}";
const DOWN: &str = "\u{25BC}";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Close,
    Rotate(u32),
    Refresh(u32),
}

struct Theme {
    main: u32,
    sub: u32,
    up: u32,
    down: u32,
    hover: (u32, f32),
}

type NowData = Option<HashMap<String, (f64, f64)>>;
type PrevData = HashMap<String, (f64, Date)>;

// ------------------------------------------------------------------ estado

struct App {
    gfx: Gfx,
    bar: HWND,
    det: HWND,
    bar_s: Surface,
    det_s: Surface,
    scale: f32,
    taskbar: RECT,
    work: RECT,
    theme: Theme,
    cfg: Config,

    data: HashMap<String, (f64, f64)>,
    prev: PrevData,
    prev_for: Option<Date>,
    loading: bool,
    loading_prev: bool,
    status: String,
    status_err: bool,

    bar_x: i32,
    bar_w: i32,
    bar_h: i32,
    rot_idx: usize,
    anim_start: Option<Instant>,
    hover: bool,
    drag: Option<(i32, i32, bool)>, // (x cursor inicial, x ventana inicial, se movio)

    det_visible: bool,
    det_hover: Option<Target>,
    targets: Vec<((f32, f32, f32, f32), Target)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Ejecuta `f` con el estado. Si ya esta en uso (mensaje reentrante), no hace nada.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn lparam_xy(lp: LPARAM) -> (i32, i32) {
    ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32)
}

fn cursor_pos() -> POINT {
    let mut p = POINT::default();
    unsafe { let _ = GetCursorPos(&mut p); }
    p
}

fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe { let _ = TrackMouseEvent(&mut t); }
}

impl App {
    // -------------------------------------------------------------- tendencia
    /// (direccion: -1 baja / 0 igual / 1 sube, porcentaje, cierre anterior)
    fn trend(&self, casa: &str, now: f64) -> Option<(i32, f64, f64)> {
        let (prev, _) = *self.prev.get(casa)?;
        if prev <= 0.0 {
            return None;
        }
        let pct = (now - prev) / prev * 100.0;
        let dir = if (now - prev).abs() < 0.005 { 0 } else if now > prev { 1 } else { -1 };
        Some((dir, pct, prev))
    }

    // -------------------------------------------------------------- barra
    fn render_bar(&mut self) {
        let s = self.scale;
        let w = BAR_W;
        let h = self.bar_h as f32 / s;
        let rt: ID2D1RenderTarget = self.bar_s.begin(self.bar_w, self.bar_h);

        // casi transparente: alfa 1/255 para que reciba clicks
        fill_rect(&rt, 0.0, 0.0, w, h, 0x000000, 1.0 / 255.0);
        if self.hover || self.drag.is_some() {
            fill_round(&rt, 2.0, 4.0, w - 2.0, h - 4.0, 4.0, self.theme.hover.0, self.theme.hover.1);
        }

        // fundido al rotar
        let a = match self.anim_start {
            Some(t) => (t.elapsed().as_secs_f32() * 1000.0 / ANIM_MS).min(1.0),
            None => 1.0,
        };

        let (casa, price, arrow) = self.bar_texts();
        let (cw, ch) = self.gfx.measure(&casa, 11.0, false);
        let (pw, ph) = self.gfx.measure(&price, 13.0, true);
        let top = (h - ch - ph) / 2.0;
        self.gfx.text(&rt, &casa, 11.0, false, (w - cw) / 2.0, top, self.theme.sub, a);

        let (aw, ah) = match &arrow {
            Some((t, _)) => self.gfx.measure(t, 9.0, false),
            None => (0.0, 0.0),
        };
        let gap = if arrow.is_some() { 4.0 } else { 0.0 };
        let px = (w - pw - gap - aw) / 2.0;
        let py = top + ch;
        self.gfx.text(&rt, &price, 13.0, true, px, py, self.theme.main, a);
        if let Some((t, color)) = arrow {
            self.gfx.text(&rt, &t, 9.0, false, px + pw + gap, py + (ph - ah) / 2.0 + 0.5, color, a);
        }

        drop(rt);
        self.bar_s.end(self.bar, None);
    }

    fn bar_texts(&self) -> (String, String, Option<(String, u32)>) {
        if self.data.is_empty() {
            let p = if self.status_err { "sin datos" } else { "..." };
            return ("Dolar".into(), p.into(), None);
        }
        let (key, name) = ROT[self.rot_idx % ROT.len()];
        let Some(&(_, venta)) = self.data.get(key) else {
            return (name.into(), "-".into(), None);
        };
        let arrow = self.trend(key, venta).map(|(dir, _, _)| match dir {
            1 => (UP.to_string(), self.theme.up),
            -1 => (DOWN.to_string(), self.theme.down),
            _ => ("=".to_string(), self.theme.sub),
        });
        (name.into(), format!("$ {}", fmt_ars(venta, 0)), arrow)
    }

    fn rotate(&mut self) {
        self.rot_idx += 1;
        self.start_fade();
    }

    fn start_fade(&mut self) {
        self.anim_start = Some(Instant::now());
        unsafe { SetTimer(self.bar, T_ANIM, 15, None) };
        self.render_bar();
    }

    // -------------------------------------------------------------- detalle
    fn render_detail(&mut self, pos: Option<POINT>) -> (i32, i32) {
        let g = &self.gfx;
        let pad_x = 14.0;
        let pad_y = 10.0;
        let gap = 18.0;
        let row_h = 21.0;

        // --- contenido de la tabla
        struct Cell {
            text: String,
            color: u32,
            bold: bool,
        }
        let cell = |t: &str, c: u32, b: bool| Cell { text: t.to_string(), color: c, bold: b };
        let mut rows: Vec<[Cell; 4]> = vec![[
            cell("", C_HEADER, false),
            cell("Compra", C_HEADER, false),
            cell("Venta", C_HEADER, false),
            cell("Var.", C_HEADER, false),
        ]];
        let mut ref_date: Option<Date> = None;
        for (key, name) in DET {
            let Some(&(compra, venta)) = self.data.get(key) else { continue };
            let var = match self.trend(key, venta) {
                Some((dir, pct, _)) => {
                    let d = self.prev[key].1;
                    if ref_date.is_none_or(|r| (d.y, d.m, d.d) > (r.y, r.m, r.d)) {
                        ref_date = Some(d);
                    }
                    let (sym, c) = match dir {
                        1 => (UP, C_UP),
                        -1 => (DOWN, C_DOWN),
                        _ => ("=", C_HEADER),
                    };
                    cell(&format!("{sym} {}%", fmt_ars(pct.abs(), 1)), c, false)
                }
                None => cell("\u{2013}", C_HEADER, false),
            };
            rows.push([
                cell(name, C_NAME, false),
                cell(&format!("$ {}", fmt_ars(compra, 2)), C_BUY, false),
                cell(&format!("$ {}", fmt_ars(venta, 2)), C_TEXT, true),
                var,
            ]);
        }
        let mut col_w = [0f32; 4];
        for r in &rows {
            for (i, c) in r.iter().enumerate() {
                col_w[i] = col_w[i].max(g.measure(&c.text, 13.0, c.bold).0);
            }
        }
        let table_w = col_w.iter().sum::<f32>() + gap * 3.0;

        // --- opciones
        let cap_w = g.measure("Rotar cada", 12.0, false).0.max(g.measure("Actualizar cada", 12.0, false).0);
        let chips_w = |opts: &[u32], suffix: &str| -> f32 {
            opts.iter().map(|v| g.measure(&format!("{v}{suffix}"), 12.0, true).0 + 16.0 + 4.0).sum::<f32>()
        };
        let settings_w = cap_w + 12.0 + chips_w(&ROTATE_OPTIONS, "s").max(chips_w(&REFRESH_OPTIONS, " min"));

        // --- encabezado y pie
        let (title_w, _) = g.measure("USD / ARS", 13.0, true);
        let (status_w, _) = g.measure(&self.status, 11.0, false);
        let header_w = title_w + 16.0 + status_w + 10.0 + 22.0;
        let footer = match ref_date {
            Some(d) => format!("Var.: contra el cierre del {}", d.ddmm()),
            None if self.data.is_empty() => String::new(),
            None => "Var.: sin datos del cierre anterior".into(),
        };
        let footer_w = g.measure(&footer, 11.0, false).0;

        let content_w = table_w.max(settings_w).max(header_w).max(footer_w);
        let w = content_w + pad_x * 2.0;
        let h = pad_y + 22.0 + 6.0 + row_h * rows.len() as f32 + 10.0 + 1.0 + 8.0 + 24.0 * 2.0
            + if footer.is_empty() { 0.0 } else { 6.0 + 15.0 }
            + pad_y;

        let s = self.scale;
        let (wpx, hpx) = ((w * s).ceil() as i32, (h * s).ceil() as i32);
        let rt: ID2D1RenderTarget = self.det_s.begin(wpx, hpx);
        let g = &self.gfx;
        let mut targets = Vec::new();

        // tarjeta
        fill_round(&rt, 0.5, 0.5, w - 0.5, h - 0.5, 10.0, 0x1E1F24, 0.95);
        stroke_round(&rt, 0.5, 0.5, w - 0.5, h - 0.5, 10.0, 0xFFFFFF, 0.2);

        // encabezado
        let mut y = pad_y;
        let (_, th) = g.measure("USD / ARS", 13.0, true);
        g.text(&rt, "USD / ARS", 13.0, true, pad_x, y + (22.0 - th) / 2.0, C_TEXT, 1.0);
        let close = (w - pad_x - 22.0, y, w - pad_x, y + 22.0);
        if self.det_hover == Some(Target::Close) {
            fill_round(&rt, close.0, close.1, close.2, close.3, 4.0, 0xFFFFFF, 0.15);
        }
        let (xw, xh) = g.measure("\u{2715}", 11.0, false);
        g.text(&rt, "\u{2715}", 11.0, false, close.0 + (22.0 - xw) / 2.0, y + (22.0 - xh) / 2.0, C_BUY, 1.0);
        targets.push((close, Target::Close));
        let (_, sh) = g.measure(&self.status, 11.0, false);
        let status_color = if self.status_err { C_UP } else { C_HEADER };
        g.text_right(&rt, &self.status, 11.0, false, close.0 - 10.0, y + (22.0 - sh) / 2.0, status_color, 1.0);
        y += 22.0 + 6.0;

        // tabla
        for r in &rows {
            let mut x = pad_x;
            for (i, c) in r.iter().enumerate() {
                let (_, ch) = g.measure(&c.text, 13.0, c.bold);
                let ty = y + (row_h - ch) / 2.0;
                if i == 0 {
                    g.text(&rt, &c.text, 13.0, c.bold, x, ty, c.color, 1.0);
                } else {
                    g.text_right(&rt, &c.text, 13.0, c.bold, x + col_w[i], ty, c.color, 1.0);
                }
                x += col_w[i] + gap;
            }
            y += row_h;
        }

        // separador
        y += 10.0;
        fill_rect(&rt, pad_x, y, w - pad_x, y + 1.0, 0xFFFFFF, 0.15);
        y += 1.0 + 8.0;

        // opciones
        for (caption, opts, suffix, selected, is_rot) in [
            ("Rotar cada", &ROTATE_OPTIONS, "s", self.cfg.rotate_seconds, true),
            ("Actualizar cada", &REFRESH_OPTIONS, " min", self.cfg.refresh_minutes, false),
        ] {
            let (_, ch) = g.measure(caption, 12.0, false);
            g.text(&rt, caption, 12.0, false, pad_x, y + (24.0 - ch) / 2.0, C_HEADER, 1.0);
            // chips alineados a la derecha
            let mut x = w - pad_x;
            for &v in opts.iter().rev() {
                let label = format!("{v}{suffix}");
                let sel = v == selected;
                let (lw, lh) = g.measure(&label, 12.0, sel);
                let cw = lw + 16.0;
                let r = (x - cw, y + 2.0, x, y + 22.0);
                let t = if is_rot { Target::Rotate(v) } else { Target::Refresh(v) };
                let (bg, ba) = if sel {
                    (C_DOWN, 1.0)
                } else if self.det_hover == Some(t) {
                    (0xFFFFFF, 0.18)
                } else {
                    (0xFFFFFF, 0.10)
                };
                fill_round(&rt, r.0, r.1, r.2, r.3, 4.0, bg, ba);
                g.text(&rt, &label, 12.0, sel, r.0 + 8.0, r.1 + (20.0 - lh) / 2.0, if sel { C_CHIP_ON_TEXT } else { C_NAME }, 1.0);
                targets.push((r, t));
                x -= cw + 4.0;
            }
            y += 24.0;
        }

        // pie
        if !footer.is_empty() {
            y += 6.0;
            g.text(&rt, &footer, 11.0, false, pad_x, y, C_HEADER, 1.0);
        }

        drop(rt);
        self.targets = targets;
        self.det_s.end(self.det, pos);
        (wpx, hpx)
    }

    fn show_detail(&mut self) {
        // primero se calcula el tamano, despues se ubica arriba de la barra, alineado a la derecha del widget
        let (wpx, hpx) = self.render_detail(None);
        let s = self.scale;
        let margin = (8.0 * s) as i32;
        let x = (self.bar_x + self.bar_w - wpx).clamp(self.work.left + margin, (self.work.right - wpx - margin).max(self.work.left));
        let y = self.taskbar.top - hpx - (10.0 * s) as i32;
        self.render_detail(Some(POINT { x, y }));
        unsafe {
            let _ = ShowWindow(self.det, SW_SHOW);
            let _ = SetWindowPos(self.det, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetForegroundWindow(self.det);
        }
        self.det_visible = true;
    }

    fn hide_detail(&mut self) {
        unsafe { let _ = ShowWindow(self.det, SW_HIDE); }
        self.det_visible = false;
        self.det_hover = None;
    }

    fn toggle_detail(&mut self) {
        if self.det_visible { self.hide_detail() } else { self.show_detail() }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Target> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        self.targets
            .iter()
            .find(|((l, t, r, b), _)| x >= *l && x < *r && y >= *t && y < *b)
            .map(|(_, t)| *t)
    }

    fn click(&mut self, t: Target) {
        match t {
            Target::Close => self.hide_detail(),
            Target::Rotate(v) => {
                self.cfg.rotate_seconds = v;
                self.cfg.save();
                unsafe { SetTimer(self.bar, T_ROTATE, v * 1000, None) };
                self.render_detail(None);
            }
            Target::Refresh(v) => {
                self.cfg.refresh_minutes = v;
                self.cfg.save();
                unsafe { SetTimer(self.bar, T_DATA, v * 60_000, None) };
                self.render_detail(None);
            }
        }
    }

    // -------------------------------------------------------------- datos
    fn start_fetch(&mut self) {
        if self.loading {
            return;
        }
        self.loading = true;
        let h = self.bar.0 as isize;
        std::thread::spawn(move || {
            let r: Box<NowData> = Box::new(net::fetch_now());
            unsafe {
                if PostMessageW(HWND(h as _), WM_APP_DATA, WPARAM(0), LPARAM(Box::into_raw(r) as isize)).is_err() {
                    // la ventana ya no existe
                }
            }
        });
    }

    fn on_data(&mut self, r: NowData) {
        self.loading = false;
        match r {
            Some(map) => {
                self.data = map;
                self.status = format!("act. {}", now_hhmm());
                self.status_err = false;
                self.load_previous();
            }
            None => {
                self.status = "sin conexion".into();
                self.status_err = true;
            }
        }
        self.render_bar();
        if self.det_visible {
            self.render_detail(None);
        }
    }

    /// El cierre anterior se busca una vez por dia.
    fn load_previous(&mut self) {
        let today = Date::today();
        if self.prev_for == Some(today) || self.loading_prev {
            return;
        }
        self.loading_prev = true;
        let h = self.bar.0 as isize;
        std::thread::spawn(move || {
            let casas: Vec<&str> = DET.iter().map(|(k, _)| *k).collect();
            let r: Box<(Date, PrevData)> = Box::new((today, net::fetch_previous(&casas, today)));
            unsafe {
                let _ = PostMessageW(HWND(h as _), WM_APP_PREV, WPARAM(0), LPARAM(Box::into_raw(r) as isize));
            }
        });
    }

    fn on_previous(&mut self, today: Date, prev: PrevData) {
        self.loading_prev = false;
        if prev.is_empty() {
            return; // se reintenta en la proxima actualizacion
        }
        self.prev = prev;
        self.prev_for = Some(today);
        self.render_bar();
        if self.det_visible {
            self.render_detail(None);
        }
    }
}

// ------------------------------------------------------------------ ventanas

fn show_menu(hwnd: HWND) -> u32 {
    unsafe {
        let menu = CreatePopupMenu().unwrap();
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("Actualizar"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("Salir"));
        let p = cursor_pos();
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        cmd.0 as u32
    }
}

extern "system" fn bar_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let handled = match msg {
            WM_TIMER => with_app(|a| match wp.0 {
                T_ROTATE => a.rotate(),
                T_DATA => a.start_fetch(),
                T_TOPMOST => {
                    // la barra de tareas tapa ventanas "topmost" al hacerle click
                    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                    let _ = SetWindowPos(a.bar, HWND_TOPMOST, 0, 0, 0, 0, flags);
                    if a.det_visible {
                        let _ = SetWindowPos(a.det, HWND_TOPMOST, 0, 0, 0, 0, flags);
                    }
                }
                T_ANIM => {
                    if a.anim_start.is_some_and(|t| t.elapsed().as_secs_f32() * 1000.0 >= ANIM_MS) {
                        a.anim_start = None;
                        let _ = KillTimer(a.bar, T_ANIM);
                    }
                    a.render_bar();
                }
                _ => {}
            })
            .is_some(),

            WM_APP_DATA => {
                let r = Box::from_raw(lp.0 as *mut NowData);
                with_app(|a| a.on_data(*r)).is_some()
            }
            WM_APP_PREV => {
                let r = Box::from_raw(lp.0 as *mut (Date, PrevData));
                let (today, prev) = *r;
                with_app(|a| a.on_previous(today, prev)).is_some()
            }

            WM_SETCURSOR => {
                SetCursor(LoadCursorW(HINSTANCE::default(), IDC_HAND).unwrap_or_default());
                return LRESULT(1);
            }
            WM_MOUSEMOVE => with_app(|a| {
                if !a.hover {
                    a.hover = true;
                    track_leave(hwnd);
                    a.render_bar();
                }
                if let Some((cx, wx, moved)) = a.drag {
                    let dx = cursor_pos().x - cx;
                    if moved || dx.abs() > 3 {
                        a.drag = Some((cx, wx, true));
                        a.bar_x = wx + dx; // solo horizontal
                        let _ = SetWindowPos(a.bar, HWND::default(), a.bar_x, a.taskbar.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
            })
            .is_some(),
            WM_MOUSELEAVE => with_app(|a| {
                a.hover = false;
                a.render_bar();
            })
            .is_some(),
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                with_app(|a| a.drag = Some((cursor_pos().x, a.bar_x, false))).is_some()
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                with_app(|a| {
                    if let Some((_, _, moved)) = a.drag.take() {
                        if moved {
                            a.cfg.bar_left = Some(a.bar_x as f64 / a.scale as f64);
                            a.cfg.save();
                        } else {
                            a.toggle_detail();
                        }
                    }
                    a.render_bar();
                })
                .is_some()
            }
            WM_RBUTTONUP => {
                // el menu corre su propio bucle de mensajes: no retener el estado mientras tanto
                match show_menu(hwnd) {
                    1 => { with_app(|a| a.start_fetch()); }
                    2 => {
                        with_app(|a| { let _ = DestroyWindow(a.det); });
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                true
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                true
            }
            _ => false,
        };
        if handled && msg != WM_DESTROY {
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

extern "system" fn det_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lp);
                match with_app(|a| a.hit(x, y)) {
                    Some(Some(t)) => { with_app(|a| a.click(t)); }
                    Some(None) => {
                        // arrastrar el panel desde cualquier parte que no sea un boton
                        let _ = ReleaseCapture();
                        SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                    }
                    None => {}
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (x, y) = lparam_xy(lp);
                with_app(|a| {
                    let t = a.hit(x, y);
                    if t != a.det_hover {
                        if a.det_hover.is_none() {
                            track_leave(hwnd);
                        }
                        a.det_hover = t;
                        a.render_detail(None);
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                with_app(|a| {
                    if a.det_hover.take().is_some() {
                        a.render_detail(None);
                    }
                });
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                let p = {
                    let mut p = cursor_pos();
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p);
                    p
                };
                let over = with_app(|a| a.hit(p.x, p.y).is_some()).unwrap_or(false);
                SetCursor(LoadCursorW(HINSTANCE::default(), if over { IDC_HAND } else { IDC_ARROW }).unwrap_or_default());
                return LRESULT(1);
            }
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => {
                with_app(|a| a.hide_detail());
                return LRESULT(0);
            }
            WM_CLOSE => {
                with_app(|a| a.hide_detail());
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

fn register(hinst: HINSTANCE, name: PCWSTR, proc_: WNDPROC) {
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: proc_,
        hInstance: hinst,
        lpszClassName: name,
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
}

/// Rectangulo de la barra de tareas y area de trabajo (pixeles fisicos).
fn taskbar_rects() -> (RECT, RECT) {
    unsafe {
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
        let tb = if SHAppBarMessage(ABM_GETTASKBARPOS, &mut abd) != 0 {
            abd.rc
        } else {
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            RECT { left: 0, top: work.bottom, right: sw, bottom: sh }
        };
        (tb, work)
    }
}

fn main() {
    unsafe {
        // una sola instancia (compartido con la version C#)
        let _mutex = CreateMutexW(None, true, w!("DolarWidget_SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinst: HINSTANCE = GetModuleHandleW(PCWSTR::null()).unwrap().into();
        register(hinst, w!("DolarWidgetBar"), Some(bar_proc));
        register(hinst, w!("DolarWidgetDetail"), Some(det_proc));

        let scale = GetDpiForSystem() as f32 / 96.0;
        let (taskbar, work) = taskbar_rects();
        let cfg = Config::load();
        let bar_w = (BAR_W * scale).round() as i32;
        let bar_h = (taskbar.bottom - taskbar.top).max((40.0 * scale) as i32);
        let bar_x = match cfg.bar_left {
            Some(l) => (l * scale as f64).round() as i32,
            None => taskbar.right - (360.0 * scale) as i32, // a la izquierda de la bandeja
        };

        let bar = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("DolarWidgetBar"),
            w!("Dolar"),
            WS_POPUP,
            bar_x,
            taskbar.top,
            bar_w,
            bar_h,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        )
        .unwrap();
        let det = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("DolarWidgetDetail"),
            w!("Dolar"),
            WS_POPUP,
            0,
            0,
            10,
            10,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        )
        .unwrap();

        let light = util::light_theme();
        let theme = Theme {
            main: if light { 0x1B1B1B } else { 0xFFFFFF },
            sub: if light { 0x5F5F5F } else { 0xB8BCC4 },
            up: if light { 0xDC2626 } else { 0xF87171 },
            down: if light { 0x16A34A } else { 0x4ADE80 },
            hover: if light { (0x000000, 0.08) } else { (0xFFFFFF, 0.10) },
        };

        let gfx = Gfx::new().unwrap();
        let dpi = 96.0 * scale;
        let app = App {
            bar_s: Surface::new(&gfx, dpi),
            det_s: Surface::new(&gfx, dpi),
            gfx,
            bar,
            det,
            scale,
            taskbar,
            work,
            theme,
            data: HashMap::new(),
            prev: HashMap::new(),
            prev_for: None,
            loading: false,
            loading_prev: false,
            status: String::new(),
            status_err: false,
            bar_x,
            bar_w,
            bar_h,
            rot_idx: 0,
            anim_start: None,
            hover: false,
            drag: None,
            det_visible: false,
            det_hover: None,
            targets: Vec::new(),
            cfg,
        };
        let (rot_ms, ref_ms) = (app.cfg.rotate_seconds * 1000, app.cfg.refresh_minutes * 60_000);
        APP.with(|a| *a.borrow_mut() = Some(app));

        with_app(|a| a.render_bar());
        let _ = ShowWindow(bar, SW_SHOWNOACTIVATE);
        SetTimer(bar, T_ROTATE, rot_ms, None);
        SetTimer(bar, T_DATA, ref_ms, None);
        SetTimer(bar, T_TOPMOST, 1000, None);
        with_app(|a| a.start_fetch());

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
