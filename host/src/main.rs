//! Mate: widgets para la barra de tareas (el "widget padre").
//!
//! - Muestra en la barra de tareas, uno al lado del otro, los widgets activados.
//! - Icono en la bandeja del sistema (y click derecho sobre la barra): activar/desactivar
//!   widgets, iniciar con Windows, actualizar, salir.
//! - Click en un widget: abre su panel de detalle. Arrastrar: mueve el grupo.
//!
//! Los widgets viven en `widgets/<nombre>` e implementan `widgets_core::Widget`.

#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use widgets_core::gfx::{Gfx, RenderTarget, Surface, fill_rect, fill_round, stroke_round};
use widgets_core::logo::draw_mate;
use widgets_core::util::{Date, exe_dir, light_theme};
use widgets_core::{Cell, Ctx, Row, Tone, Value, Widget, color, json};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

// ------------------------------------------------------------------ constantes

const WM_APP_RESULT: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const WM_APP_CLOSE_PANEL: u32 = WM_APP + 3;
const WM_MOUSELEAVE: u32 = 0x02A3;

// timers del host; los de cada widget son WIDGET_TIMER_BASE + slot * 100 + key
const T_TOPMOST: usize = 1;
const T_ANIM: usize = 2;
const T_DAY: usize = 3;
const WIDGET_TIMER_BASE: usize = 1000;

const ANIM_MS: f32 = 350.0;
const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_NAME: PCWSTR = w!("Mate");
/// Nombre anterior del programa: si sigue en el arranque, se reemplaza por el nuevo.
const OLD_RUN_NAME: PCWSTR = w!("WidgetsWindows");

// menu
const CMD_REFRESH: usize = 1;
const CMD_AUTOSTART: usize = 2;
const CMD_QUIT: usize = 3;
const CMD_WIDGET: usize = 100;

/// Todos los widgets disponibles, en el orden en que aparecen en la barra (izquierda a derecha).
fn all_widgets() -> Vec<Box<dyn Widget>> {
    vec![Box::new(widget_feriados::Feriados::new()), Box::new(widget_dolar::Dolar::new())]
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Close,
    Opt(usize, u32),
}

struct Theme {
    main: u32,
    sub: u32,
    up: u32,
    down: u32,
    accent: u32,
    hover: (u32, f32),
}

impl Theme {
    /// Colores para el texto sobre la barra de tareas, segun el tema actual de Windows.
    fn current() -> Theme {
        let light = light_theme();
        Theme {
            main: if light { 0x1B1B1B } else { 0xFFFFFF },
            sub: if light { 0x5F5F5F } else { 0xB8BCC4 },
            up: if light { 0xDC2626 } else { 0xF87171 },
            down: if light { 0x16A34A } else { 0x4ADE80 },
            accent: if light { 0xB45309 } else { 0xFBBF24 },
            hover: if light { (0x000000, 0.08) } else { (0xFFFFFF, 0.10) },
        }
    }

    fn tone(&self, t: Tone) -> u32 {
        match t {
            Tone::Normal => self.main,
            Tone::Sub => self.sub,
            Tone::Up => self.up,
            Tone::Down => self.down,
            Tone::Accent => self.accent,
        }
    }
}

struct Slot {
    w: Box<dyn Widget>,
    enabled: bool,
    timers: HashSet<u32>,
}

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
    cfg: Value,
    icon: HICON,

    slots: Vec<Slot>,
    bar_right: i32, // borde derecho del grupo (px): al agregar widgets crece hacia la izquierda
    bar_x: i32,
    bar_w: i32,
    bar_h: i32,
    hover: Option<usize>,
    drag: Option<(i32, i32, bool)>, // (x cursor inicial, borde derecho inicial, se movio)
    anim: HashMap<usize, Instant>,
    day: Date,

    panel_for: Option<usize>,
    det_hover: Option<Target>,
    targets: Vec<((f32, f32, f32, f32), Target)>,

    chart: HWND,
    chart_s: Surface,
    chart_for: Option<u32>,
    hover_rows: Vec<((f32, f32, f32, f32), u32)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    // gancho de mouse activo mientras el panel esta abierto, y ventanas que no cuentan como "afuera"
    static HOOK: std::cell::Cell<Option<(HHOOK, HWND, HWND)>> = const { std::cell::Cell::new(None) };
}

/// Mientras el panel esta abierto: un click fuera del panel y de la barra lo cierra.
/// (WH_MOUSE_LL solo observa; corre en este mismo hilo y siempre pasa el evento al siguiente.)
extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let msg = wp.0 as u32;
        if code >= 0 && matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
            if let Some((_, bar, det)) = HOOK.get() {
                let pt = (*(lp.0 as *const MSLLHOOKSTRUCT)).pt;
                let inside = |h: HWND| {
                    let mut r = RECT::default();
                    GetWindowRect(h, &mut r).is_ok() && pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
                };
                if !inside(det) && !inside(bar) {
                    let _ = PostMessageW(det, WM_APP_CLOSE_PANEL, WPARAM(0), LPARAM(0));
                }
            }
        }
        CallNextHookEx(HHOOK::default(), code, wp, lp)
    }
}

fn install_click_outside(bar: HWND, det: HWND) {
    if HOOK.get().is_some() {
        return;
    }
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(PCWSTR::null()).unwrap_or_default().into();
        if let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), hinst, 0) {
            HOOK.set(Some((h, bar, det)));
        }
    }
}

fn remove_click_outside() {
    if let Some((h, _, _)) = HOOK.take() {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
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
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

fn config_path() -> PathBuf {
    exe_dir().join("widgets.json")
}

fn tray_data(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    for (i, c) in "Mate".encode_utf16().enumerate() {
        nid.szTip[i] = c;
    }
    nid
}

// ------------------------------------------------------------------ inicio con Windows (HKCU\...\Run)

fn exe_cmd() -> String {
    format!("\"{}\"", std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default())
}

fn autostart_enabled() -> bool {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) };
    if r.is_err() {
        return false;
    }
    let len = (size as usize / 2).saturating_sub(1);
    String::from_utf16_lossy(&buf[..len]).eq_ignore_ascii_case(&exe_cmd())
}

/// Al abrir: si el programa estaba en el arranque con el nombre viejo, o con otra
/// ruta (porque se movio la carpeta), se actualiza para que apunte a este .exe.
fn fix_autostart() {
    let exists = |name: PCWSTR| unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, name, RRF_RT_REG_SZ, None, None, None).is_ok() };
    if exists(OLD_RUN_NAME) {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, OLD_RUN_NAME);
        }
        set_autostart(true);
    } else if exists(RUN_NAME) && !autostart_enabled() {
        set_autostart(true);
    }
}

fn set_autostart(on: bool) {
    unsafe {
        if on {
            let v: Vec<u16> = exe_cmd().encode_utf16().chain(std::iter::once(0)).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
        }
    }
}

// ------------------------------------------------------------------ App

impl App {
    fn enabled(&self) -> Vec<usize> {
        (0..self.slots.len()).filter(|&i| self.slots[i].enabled).collect()
    }

    // -------------------------------------------------------------- llamadas a widgets
    fn call(&mut self, i: usize, f: impl FnOnce(&mut dyn Widget, &mut Ctx)) {
        let mut ctx = Ctx::default();
        f(self.slots[i].w.as_mut(), &mut ctx);
        self.apply(i, ctx);
    }

    fn apply(&mut self, i: usize, ctx: Ctx) {
        let base = WIDGET_TIMER_BASE + i * 100;
        unsafe {
            for (key, ms) in ctx.timers {
                SetTimer(self.bar, base + key as usize, ms.max(100), None);
                self.slots[i].timers.insert(key);
            }
            for key in ctx.kill {
                let _ = KillTimer(self.bar, base + key as usize);
                self.slots[i].timers.remove(&key);
            }
        }
        for task in ctx.tasks {
            let h = self.bar.0 as isize;
            std::thread::spawn(move || {
                let r: Box<(usize, Box<dyn std::any::Any + Send>)> = Box::new((i, task()));
                unsafe {
                    let _ = PostMessageW(HWND(h as _), WM_APP_RESULT, WPARAM(0), LPARAM(Box::into_raw(r) as isize));
                }
            });
        }
        if ctx.save {
            self.save_config();
        }
        if !self.slots[i].enabled {
            return;
        }
        if ctx.fade {
            self.anim.insert(i, Instant::now());
            unsafe { SetTimer(self.bar, T_ANIM, 15, None) };
        }
        if ctx.redraw {
            self.render_bar();
            if self.panel_for == Some(i) {
                self.render_panel(None);
                if self.chart_for.is_some() {
                    self.render_chart();
                }
            }
        }
    }

    fn set_enabled(&mut self, i: usize, on: bool) {
        if self.slots[i].enabled == on {
            return;
        }
        self.slots[i].enabled = on;
        if on {
            self.call(i, |w, c| w.start(c));
        } else {
            let base = WIDGET_TIMER_BASE + i * 100;
            for key in std::mem::take(&mut self.slots[i].timers) {
                unsafe {
                    let _ = KillTimer(self.bar, base + key as usize);
                }
            }
            self.slots[i].w.stop();
            if self.panel_for == Some(i) {
                self.hide_panel();
            }
        }
        self.save_config();
        self.render_bar();
    }

    fn save_config(&mut self) {
        let mut cfg = json!({
            "BarRight": (self.bar_right as f64 / self.scale as f64 * 100.0).round() / 100.0,
            "Enabled": self.slots.iter().filter(|s| s.enabled).map(|s| s.w.id()).collect::<Vec<_>>(),
        });
        for s in &self.slots {
            cfg[s.w.id()] = s.w.config();
        }
        self.cfg = cfg;
        let _ = std::fs::write(config_path(), serde_json::to_string_pretty(&self.cfg).unwrap_or_default());
    }

    // -------------------------------------------------------------- barra
    fn render_bar(&mut self) {
        let en = self.enabled();
        unsafe {
            let _ = ShowWindow(self.bar, if en.is_empty() { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
        if en.is_empty() {
            return;
        }
        let s = self.scale;
        let total: f32 = en.iter().map(|&i| self.slots[i].w.bar_width()).sum();
        self.bar_w = (total * s).round() as i32;
        self.bar_x = self.bar_right - self.bar_w;
        let h = self.bar_h as f32 / s;
        let rt: RenderTarget = self.bar_s.begin(self.bar_w, self.bar_h);

        // casi transparente: alfa 1/255 para que reciba clicks
        fill_rect(&rt, 0.0, 0.0, total, h, 0x000000, 1.0 / 255.0);
        let mut x = 0.0;
        for &i in &en {
            let w = self.slots[i].w.bar_width();
            if self.hover == Some(i) || self.drag.is_some_and(|d| d.2) {
                fill_round(&rt, x + 2.0, 4.0, x + w - 2.0, h - 4.0, 4.0, self.theme.hover.0, self.theme.hover.1);
            }
            let a = match self.anim.get(&i) {
                Some(t) => (t.elapsed().as_secs_f32() * 1000.0 / ANIM_MS).min(1.0),
                None => 1.0,
            };
            self.draw_slot(&rt, i, x, w, h, a);
            x += w;
        }
        drop(rt);
        self.bar_s.end(self.bar, Some(POINT { x: self.bar_x, y: self.taskbar.top }));
    }

    fn draw_slot(&self, rt: &RenderTarget, i: usize, x: f32, w: f32, h: f32, a: f32) {
        let g = &self.gfx;
        let c = self.slots[i].w.bar();
        let max = w - 8.0;
        let top = g.fit(&c.top, 11.0, false, max);
        let (sw, sh) = match &c.suffix {
            Some((t, _)) => g.measure(t, 9.0, false),
            None => (0.0, 0.0),
        };
        let gap = if c.suffix.is_some() { 4.0 } else { 0.0 };
        let bottom = g.fit(&c.bottom, 13.0, true, max - sw - gap);
        let (tw, th) = g.measure(&top, 11.0, false);
        let (bw, bh) = g.measure(&bottom, 13.0, true);
        let y = (h - th - bh) / 2.0;
        g.text(rt, &top, 11.0, false, x + (w - tw) / 2.0, y, self.theme.sub, a);
        let bx = x + (w - bw - gap - sw) / 2.0;
        g.text(rt, &bottom, 13.0, true, bx, y + th, self.theme.tone(c.bottom_tone), a);
        if let Some((t, tone)) = &c.suffix {
            g.text(rt, t, 9.0, false, bx + bw + gap, y + th + (bh - sh) / 2.0 + 0.5, self.theme.tone(*tone), a);
        }
    }

    /// Widget bajo la coordenada x (px, relativa a la ventana) y su borde derecho (px de pantalla).
    fn slot_at(&self, px: i32) -> Option<(usize, i32)> {
        let xd = px as f32 / self.scale;
        let mut x = 0.0;
        for i in self.enabled() {
            let w = self.slots[i].w.bar_width();
            if xd >= x && xd < x + w {
                return Some((i, self.bar_x + ((x + w) * self.scale).round() as i32));
            }
            x += w;
        }
        None
    }

    // -------------------------------------------------------------- panel
    fn render_panel(&mut self, pos: Option<POINT>) -> (i32, i32) {
        let Some(i) = self.panel_for else { return (0, 0) };
        let content = self.slots[i].w.panel();
        let options = self.slots[i].w.options();
        let g = &self.gfx;
        let (pad_x, pad_y, gap, row_h, note_h) = (14.0, 10.0, 18.0, 21.0, 20.0);

        // recortar celdas con ancho maximo
        let fit_cell = |c: &Cell, size: f32| -> String {
            match c.max_w {
                Some(m) => g.fit(&c.text, size, c.bold, m),
                None => c.text.clone(),
            }
        };
        let rows: Vec<Row> = content
            .rows
            .iter()
            .map(|r| match r {
                Row::Cells(cells) => Row::Cells(cells.iter().map(|c| Cell { text: fit_cell(c, 13.0), ..c.clone() }).collect()),
                Row::HoverCells(id, cells) => Row::HoverCells(*id, cells.iter().map(|c| Cell { text: fit_cell(c, 13.0), ..c.clone() }).collect()),
                Row::Note(c) => Row::Note(Cell { text: fit_cell(c, 11.5), ..c.clone() }),
                Row::Space(h) => Row::Space(*h),
            })
            .collect();

        // columnas
        let ncols = rows.iter().map(|r| if let Row::Cells(c) | Row::HoverCells(_, c) = r { c.len() } else { 0 }).max().unwrap_or(0);
        let mut col_w = vec![0f32; ncols];
        let mut note_w = 0f32;
        let mut height_rows = 0f32;
        for r in &rows {
            match r {
                Row::Cells(cells) | Row::HoverCells(_, cells) => {
                    for (k, c) in cells.iter().enumerate() {
                        col_w[k] = col_w[k].max(g.measure(&c.text, 13.0, c.bold).0);
                    }
                    height_rows += row_h;
                }
                Row::Note(c) => {
                    note_w = note_w.max(g.measure(&c.text, 11.5, c.bold).0);
                    height_rows += note_h;
                }
                Row::Space(h) => height_rows += h,
            }
        }
        let table_w = col_w.iter().sum::<f32>() + gap * ncols.saturating_sub(1) as f32;

        // opciones
        let cap_w = options.iter().map(|o| g.measure(&o.caption, 12.0, false).0).fold(0.0, f32::max);
        let opts_w = options
            .iter()
            .map(|o| cap_w + 12.0 + o.choices.iter().map(|(l, _)| g.measure(l, 12.0, true).0 + 16.0 + 4.0).sum::<f32>())
            .fold(0.0, f32::max);

        // encabezado y pie
        let (title_w, _) = g.measure(&content.title, 13.0, true);
        let (status_w, _) = g.measure(&content.status, 11.0, false);
        let header_w = title_w + 16.0 + status_w + 10.0 + 22.0;
        let footer_w = content.footer.iter().map(|f| g.measure(f, 11.0, false).0).fold(0.0, f32::max);

        let w = table_w.max(note_w).max(opts_w).max(header_w).max(footer_w) + pad_x * 2.0;
        let h = pad_y
            + 22.0
            + 6.0
            + height_rows
            + if options.is_empty() { 0.0 } else { 10.0 + 1.0 + 8.0 + 24.0 * options.len() as f32 }
            + if content.footer.is_empty() { 0.0 } else { 6.0 + 15.0 * content.footer.len() as f32 }
            + pad_y;

        let s = self.scale;
        let (wpx, hpx) = ((w * s).ceil() as i32, (h * s).ceil() as i32);
        let rt: RenderTarget = self.det_s.begin(wpx, hpx);
        let g = &self.gfx;
        let mut targets = Vec::new();

        // tarjeta
        fill_round(&rt, 0.5, 0.5, w - 0.5, h - 0.5, 10.0, 0x1E1F24, 0.95);
        stroke_round(&rt, 0.5, 0.5, w - 0.5, h - 0.5, 10.0, 0xFFFFFF, 0.2);

        // encabezado
        let mut y = pad_y;
        let (_, th) = g.measure(&content.title, 13.0, true);
        g.text(&rt, &content.title, 13.0, true, pad_x, y + (22.0 - th) / 2.0, color::TEXT, 1.0);
        let close = (w - pad_x - 22.0, y, w - pad_x, y + 22.0);
        if self.det_hover == Some(Target::Close) {
            fill_round(&rt, close.0, close.1, close.2, close.3, 4.0, 0xFFFFFF, 0.15);
        }
        let (xw, xh) = g.measure("\u{2715}", 11.0, false);
        g.text(&rt, "\u{2715}", 11.0, false, close.0 + (22.0 - xw) / 2.0, y + (22.0 - xh) / 2.0, color::MUTED, 1.0);
        targets.push((close, Target::Close));
        let (_, sh) = g.measure(&content.status, 11.0, false);
        let status_color = if content.status_err { color::UP } else { color::HEADER };
        g.text_right(&rt, &content.status, 11.0, false, close.0 - 10.0, y + (22.0 - sh) / 2.0, status_color, 1.0);
        y += 22.0 + 6.0;

        // filas
        let mut hover_rows = Vec::new();
        for r in &rows {
            match r {
                Row::Cells(cells) | Row::HoverCells(_, cells) => {
                    if let Row::HoverCells(id, _) = r {
                        let rr = (pad_x - 6.0, y, w - pad_x + 6.0, y + row_h);
                        if self.chart_for == Some(*id) {
                            fill_round(&rt, rr.0, rr.1, rr.2, rr.3, 4.0, 0xFFFFFF, 0.07);
                        }
                        hover_rows.push((rr, *id));
                    }
                    let mut x = pad_x;
                    for (k, c) in cells.iter().enumerate() {
                        let (_, ch) = g.measure(&c.text, 13.0, c.bold);
                        let ty = y + (row_h - ch) / 2.0;
                        if c.right {
                            g.text_right(&rt, &c.text, 13.0, c.bold, x + col_w[k], ty, c.color, 1.0);
                        } else {
                            g.text(&rt, &c.text, 13.0, c.bold, x, ty, c.color, 1.0);
                        }
                        x += col_w[k] + gap;
                    }
                    y += row_h;
                }
                Row::Note(c) => {
                    let (_, ch) = g.measure(&c.text, 11.5, c.bold);
                    g.text(&rt, &c.text, 11.5, c.bold, pad_x, y + (note_h - ch) / 2.0, c.color, 1.0);
                    y += note_h;
                }
                Row::Space(hh) => y += hh,
            }
        }

        // opciones
        if !options.is_empty() {
            y += 10.0;
            fill_rect(&rt, pad_x, y, w - pad_x, y + 1.0, 0xFFFFFF, 0.15);
            y += 1.0 + 8.0;
            for (row, o) in options.iter().enumerate() {
                let (_, ch) = g.measure(&o.caption, 12.0, false);
                g.text(&rt, &o.caption, 12.0, false, pad_x, y + (24.0 - ch) / 2.0, color::HEADER, 1.0);
                let mut x = w - pad_x; // chips alineados a la derecha
                for (label, v) in o.choices.iter().rev() {
                    let sel = *v == o.selected;
                    let (lw, lh) = g.measure(label, 12.0, sel);
                    let cw = lw + 16.0;
                    let r = (x - cw, y + 2.0, x, y + 22.0);
                    let t = Target::Opt(row, *v);
                    let (bg, ba) = if sel {
                        (color::DOWN, 1.0)
                    } else if self.det_hover == Some(t) {
                        (0xFFFFFF, 0.18)
                    } else {
                        (0xFFFFFF, 0.10)
                    };
                    fill_round(&rt, r.0, r.1, r.2, r.3, 4.0, bg, ba);
                    g.text(&rt, label, 12.0, sel, r.0 + 8.0, r.1 + (20.0 - lh) / 2.0, if sel { 0x0B1A10 } else { color::NAME }, 1.0);
                    targets.push((r, t));
                    x -= cw + 4.0;
                }
                y += 24.0;
            }
        }

        // pie
        if !content.footer.is_empty() {
            y += 6.0;
            for f in &content.footer {
                g.text(&rt, f, 11.0, false, pad_x, y, color::HEADER, 1.0);
                y += 15.0;
            }
        }

        drop(rt);
        self.targets = targets;
        self.hover_rows = hover_rows;
        // si cambia el alto con el panel abierto, mantenerlo anclado por abajo (no tapar la barra)
        let pos = pos.or_else(|| {
            let mut r = RECT::default();
            unsafe { GetWindowRect(self.det, &mut r) }.ok()?;
            (self.panel_for.is_some() && r.bottom - r.top != hpx).then_some(POINT { x: r.left, y: r.bottom - hpx })
        });
        self.det_s.end(self.det, pos);
        (wpx, hpx)
    }

    fn show_panel(&mut self, i: usize, slot_right: i32) {
        self.panel_for = Some(i);
        self.det_hover = None;
        // primero se calcula el tamano; despues se ubica arriba de la barra, alineado al widget
        let (wpx, hpx) = self.render_panel(None);
        let s = self.scale;
        let margin = (8.0 * s) as i32;
        let x = (slot_right - wpx).clamp(self.work.left + margin, (self.work.right - wpx - margin).max(self.work.left));
        let y = self.taskbar.top - hpx - (10.0 * s) as i32;
        self.render_panel(Some(POINT { x, y }));
        unsafe {
            let _ = ShowWindow(self.det, SW_SHOW);
            let _ = SetWindowPos(self.det, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetForegroundWindow(self.det);
        }
        install_click_outside(self.bar, self.det);
    }

    fn hide_panel(&mut self) {
        remove_click_outside();
        self.hide_chart();
        unsafe {
            let _ = ShowWindow(self.det, SW_HIDE);
        }
        self.panel_for = None;
        self.det_hover = None;
    }

    // -------------------------------------------------------------- grafico (hover sobre una fila)
    fn hover_row_at(&self, x: i32, y: i32) -> Option<u32> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        self.hover_rows.iter().find(|((l, t, r, b), _)| x >= *l && x < *r && y >= *t && y < *b).map(|(_, id)| *id)
    }

    fn set_chart_row(&mut self, row: Option<u32>) {
        if row == self.chart_for {
            return;
        }
        self.chart_for = row;
        self.render_panel(None); // resalta la fila
        self.render_chart();
    }

    fn hide_chart(&mut self) {
        self.chart_for = None;
        unsafe {
            let _ = ShowWindow(self.chart, SW_HIDE);
        }
    }

    fn render_chart(&mut self) {
        let chart = match (self.panel_for, self.chart_for) {
            (Some(i), Some(id)) => self.slots[i].w.hover(id),
            _ => None,
        };
        let Some(ch) = chart.filter(|c| c.points.len() >= 2) else {
            unsafe {
                let _ = ShowWindow(self.chart, SW_HIDE);
            }
            return;
        };
        let g = &self.gfx;
        let (w, h) = (320.0f32, 184.0f32);
        let s = self.scale;
        let (wpx, hpx) = ((w * s).ceil() as i32, (h * s).ceil() as i32);
        let vals: Vec<f64> = ch.points.iter().map(|p| p.1).collect();
        let (mut lo, mut hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let fmt = |v: f64| format!("{}{}", ch.prefix, widgets_core::util::fmt_ars(v, ch.decimals));
        let (lo_txt, hi_txt) = (fmt(lo), fmt(hi));
        if (hi - lo).abs() < 1e-9 {
            lo -= 1.0;
            hi += 1.0;
        }

        let rt: RenderTarget = self.chart_s.begin(wpx, hpx);
        fill_round(&rt, 0.5, 0.5, w - 0.5, h - 0.5, 10.0, 0x1E1F24, 0.97);
        stroke_round(&rt, 0.5, 0.5, w - 0.5, h - 0.5, 10.0, 0xFFFFFF, 0.2);

        // titulo, variacion y minimo/maximo
        let pad = 14.0;
        g.text(&rt, &ch.title, 13.0, true, pad, 10.0, color::TEXT, 1.0);
        if let Some((b, c)) = &ch.badge {
            g.text_right(&rt, b, 12.0, true, w - pad, 11.0, *c, 1.0);
        }
        g.text(&rt, &format!("mín {lo_txt}  ·  máx {hi_txt}"), 11.0, false, pad, 30.0, color::HEADER, 1.0);

        // area del grafico
        let ylab_w = g.measure(&hi_txt, 10.0, false).0.max(g.measure(&lo_txt, 10.0, false).0);
        let (left, right, top, bottom) = (pad + ylab_w + 8.0, w - pad - 4.0, 56.0, h - 26.0);
        for (yy, label) in [(top, &hi_txt), (bottom, &lo_txt)] {
            widgets_core::gfx::line(&rt, left, yy, right, yy, 1.0, 0xFFFFFF, 0.10);
            let (_, lh) = g.measure(label, 10.0, false);
            g.text_right(&rt, label, 10.0, false, left - 8.0, yy - lh / 2.0, color::HEADER, 1.0);
        }
        let n = ch.points.len();
        let px = |k: usize| left + (right - left) * k as f32 / (n - 1) as f32;
        let py = |v: f64| bottom - ((v - lo) / (hi - lo)) as f32 * (bottom - top);
        for k in 1..n {
            widgets_core::gfx::line(&rt, px(k - 1), py(vals[k - 1]), px(k), py(vals[k]), 2.0, ch.color, 1.0);
        }
        if n <= 12 {
            for k in 0..n - 1 {
                widgets_core::gfx::dot(&rt, px(k), py(vals[k]), 2.5, ch.color, 1.0);
            }
        }
        // ultimo punto destacado
        widgets_core::gfx::dot(&rt, px(n - 1), py(vals[n - 1]), 5.0, ch.color, 0.25);
        widgets_core::gfx::dot(&rt, px(n - 1), py(vals[n - 1]), 3.0, ch.color, 1.0);

        // etiquetas del eje X: primera, del medio y ultima
        let ly = bottom + 7.0;
        g.text(&rt, &ch.points[0].0, 10.0, false, left - 2.0, ly, color::HEADER, 1.0);
        g.text_right(&rt, &ch.points[n - 1].0, 10.0, false, right + 2.0, ly, color::HEADER, 1.0);
        if n > 4 {
            let m = n / 2;
            let (mw, _) = g.measure(&ch.points[m].0, 10.0, false);
            g.text(&rt, &ch.points[m].0, 10.0, false, px(m) - mw / 2.0, ly, color::HEADER, 1.0);
        }
        drop(rt);

        // posicion: a la izquierda del panel (o a la derecha si no entra), a la altura de la fila
        let mut pr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.det, &mut pr);
        }
        let row_mid = self
            .hover_rows
            .iter()
            .find(|(_, id)| Some(*id) == self.chart_for)
            .map(|((_, t, _, b), _)| pr.top + ((t + b) / 2.0 * s) as i32)
            .unwrap_or(pr.top);
        let gap = (8.0 * s) as i32;
        let x = if pr.left - wpx - gap >= self.work.left { pr.left - wpx - gap } else { pr.right + gap };
        let y = (row_mid - hpx / 2).clamp(self.work.top + gap, (self.work.bottom - hpx - gap).max(self.work.top));
        self.chart_s.end(self.chart, Some(POINT { x, y }));
        unsafe {
            let _ = ShowWindow(self.chart, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.chart, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Target> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        self.targets.iter().find(|((l, t, r, b), _)| x >= *l && x < *r && y >= *t && y < *b).map(|(_, t)| *t)
    }

    fn click(&mut self, t: Target) {
        match t {
            Target::Close => self.hide_panel(),
            Target::Opt(row, v) => {
                if let Some(i) = self.panel_for {
                    self.call(i, |w, c| w.set_option(row, v, c));
                    self.render_panel(None);
                }
            }
        }
    }

    fn new_day_check(&mut self) {
        let today = Date::today();
        if today != self.day {
            self.day = today;
            for i in self.enabled() {
                self.call(i, |w, c| w.on_new_day(c));
            }
        }
    }
}

// ------------------------------------------------------------------ menu (bandeja y click derecho)

struct MenuInfo {
    widgets: Vec<(String, bool)>,
    autostart: bool,
}

fn show_menu(hwnd: HWND) {
    let Some(info) = with_app(|a| MenuInfo { widgets: a.slots.iter().map(|s| (s.w.name().to_string(), s.enabled)).collect(), autostart: autostart_enabled() }) else {
        return;
    };
    // el menu corre su propio bucle de mensajes: no retener el estado mientras tanto
    let cmd = unsafe {
        let menu = CreatePopupMenu().unwrap();
        for (k, (name, on)) in info.widgets.iter().enumerate() {
            let flags = if *on { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(menu, flags, CMD_WIDGET + k, &HSTRING::from(name.as_str()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_REFRESH, w!("Actualizar"));
        let _ = AppendMenuW(menu, if info.autostart { MF_STRING | MF_CHECKED } else { MF_STRING }, CMD_AUTOSTART, w!("Iniciar con Windows"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("Salir"));
        let p = cursor_pos();
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        cmd.0 as usize
    };
    match cmd {
        CMD_REFRESH => {
            with_app(|a| {
                for i in a.enabled() {
                    a.call(i, |w, c| w.refresh(c));
                }
            });
        }
        CMD_AUTOSTART => set_autostart(!info.autostart),
        CMD_QUIT => {
            with_app(|a| unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(a.bar, a.icon));
                let _ = DestroyWindow(a.det);
            });
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        c if c >= CMD_WIDGET => {
            let k = c - CMD_WIDGET;
            with_app(|a| {
                if k < a.slots.len() {
                    let on = !a.slots[k].enabled;
                    a.set_enabled(k, on);
                }
            });
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ ventanas

static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

extern "system" fn bar_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if TASKBAR_CREATED.get().is_some_and(|m| *m == msg) {
            // se reinicio el Explorador: volver a poner el icono y reubicar la barra
            with_app(|a| {
                let _ = Shell_NotifyIconW(NIM_ADD, &tray_data(a.bar, a.icon));
                let (tb, work) = taskbar_rects();
                a.taskbar = tb;
                a.work = work;
                a.bar_h = (tb.bottom - tb.top).max((40.0 * a.scale) as i32);
                a.render_bar();
            });
            return LRESULT(0);
        }
        match msg {
            WM_SETTINGCHANGE => {
                // al cambiar el tema claro/oscuro llega con lParam = "ImmersiveColorSet";
                // se relee el tema ante cualquier aviso y solo se redibuja si cambio
                with_app(|a| {
                    let t = Theme::current();
                    if t.main != a.theme.main {
                        a.theme = t;
                        a.render_bar();
                    }
                });
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_TIMER => {
                let id = wp.0;
                with_app(|a| match id {
                    T_TOPMOST => {
                        // la barra de tareas tapa ventanas "topmost" al hacerle click
                        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                        let _ = SetWindowPos(a.bar, HWND_TOPMOST, 0, 0, 0, 0, flags);
                        if a.panel_for.is_some() {
                            let _ = SetWindowPos(a.det, HWND_TOPMOST, 0, 0, 0, 0, flags);
                        }
                    }
                    T_ANIM => {
                        a.anim.retain(|_, t| t.elapsed().as_secs_f32() * 1000.0 < ANIM_MS);
                        if a.anim.is_empty() {
                            let _ = KillTimer(a.bar, T_ANIM);
                        }
                        a.render_bar();
                    }
                    T_DAY => a.new_day_check(),
                    id if id >= WIDGET_TIMER_BASE => {
                        let (i, key) = ((id - WIDGET_TIMER_BASE) / 100, ((id - WIDGET_TIMER_BASE) % 100) as u32);
                        if i < a.slots.len() && a.slots[i].enabled {
                            a.call(i, |w, c| w.on_timer(key, c));
                        }
                    }
                    _ => {}
                });
                return LRESULT(0);
            }
            WM_APP_RESULT => {
                let r = Box::from_raw(lp.0 as *mut (usize, Box<dyn std::any::Any + Send>));
                let (i, result) = *r;
                with_app(|a| a.call(i, |w, c| w.on_result(result, c)));
                return LRESULT(0);
            }
            WM_APP_TRAY => {
                let ev = (lp.0 & 0xFFFF) as u32;
                if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                    show_menu(hwnd);
                }
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(HINSTANCE::default(), IDC_HAND).unwrap_or_default());
                return LRESULT(1);
            }
            WM_MOUSEMOVE => {
                let (x, _) = lparam_xy(lp);
                with_app(|a| {
                    let over = a.slot_at(x).map(|s| s.0);
                    if over != a.hover {
                        if a.hover.is_none() {
                            track_leave(hwnd);
                        }
                        a.hover = over;
                        a.render_bar();
                    }
                    if let Some((cx, right, moved)) = a.drag {
                        let dx = cursor_pos().x - cx;
                        if moved || dx.abs() > 3 {
                            a.drag = Some((cx, right, true));
                            a.bar_right = right + dx; // solo horizontal
                            a.render_bar();
                        }
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                with_app(|a| {
                    a.hover = None;
                    a.render_bar();
                });
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                with_app(|a| a.drag = Some((cursor_pos().x, a.bar_right, false)));
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                let (x, _) = lparam_xy(lp);
                with_app(|a| {
                    if let Some((_, _, moved)) = a.drag.take() {
                        if moved {
                            a.save_config();
                        } else if let Some((i, right)) = a.slot_at(x) {
                            if a.panel_for == Some(i) {
                                a.hide_panel();
                            } else {
                                a.show_panel(i, right);
                            }
                        }
                    }
                    a.render_bar();
                });
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                show_menu(hwnd);
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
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
                    Some(Some(t)) => {
                        with_app(|a| a.click(t));
                    }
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
                track_leave(hwnd);
                with_app(|a| {
                    let t = a.hit(x, y);
                    if t != a.det_hover {
                        a.det_hover = t;
                        a.render_panel(None);
                    }
                    let row = a.hover_row_at(x, y);
                    a.set_chart_row(row);
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                with_app(|a| {
                    if a.det_hover.take().is_some() {
                        a.render_panel(None);
                    }
                    a.set_chart_row(None);
                });
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                let mut p = cursor_pos();
                let _ = ScreenToClient(hwnd, &mut p);
                let over = with_app(|a| a.hit(p.x, p.y).is_some()).unwrap_or(false);
                SetCursor(LoadCursorW(HINSTANCE::default(), if over { IDC_HAND } else { IDC_ARROW }).unwrap_or_default());
                return LRESULT(1);
            }
            WM_APP_CLOSE_PANEL => {
                with_app(|a| a.hide_panel());
                return LRESULT(0);
            }
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => {
                with_app(|a| a.hide_panel());
                return LRESULT(0);
            }
            WM_CLOSE => {
                with_app(|a| a.hide_panel());
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

/// Ventana del grafico: solo se muestra; los clicks la atraviesan (WS_EX_TRANSPARENT).
extern "system" fn chart_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn register(hinst: HINSTANCE, name: PCWSTR, proc_: WNDPROC) {
    let wc = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: proc_, hInstance: hinst, lpszClassName: name, ..Default::default() };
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
            RECT { left: 0, top: work.bottom, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) }
        };
        (tb, work)
    }
}

/// Icono de la bandeja: el logo (un mate).
fn tray_icon(g: &Gfx) -> HICON {
    let px = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    g.make_icon(px, draw_mate)
}

fn main() {
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("Mate_SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        fix_autostart();
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));

        let hinst: HINSTANCE = GetModuleHandleW(PCWSTR::null()).unwrap().into();
        register(hinst, w!("MateBar"), Some(bar_proc));
        register(hinst, w!("MatePanel"), Some(det_proc));
        register(hinst, w!("MateChart"), Some(chart_proc));

        let scale = GetDpiForSystem() as f32 / 96.0;
        let (taskbar, work) = taskbar_rects();
        let bar_h = (taskbar.bottom - taskbar.top).max((40.0 * scale) as i32);

        // configuracion
        let cfg: Value = std::fs::read_to_string(config_path())
            .ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or(Value::Null);
        let enabled_ids: Option<Vec<String>> = cfg["Enabled"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect());
        let mut slots: Vec<Slot> = all_widgets()
            .into_iter()
            .map(|mut w| {
                w.load_config(&cfg[w.id()]);
                let enabled = enabled_ids.as_ref().is_none_or(|ids| ids.iter().any(|id| id == w.id()));
                Slot { w, enabled, timers: HashSet::new() }
            })
            .collect();
        slots.shrink_to_fit();
        let bar_right = match cfg["BarRight"].as_f64() {
            Some(r) => (r * scale as f64).round() as i32,
            None => taskbar.right - (250.0 * scale) as i32, // a la izquierda de la bandeja del sistema
        };

        let bar = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("MateBar"),
            w!("Mate"),
            WS_POPUP,
            bar_right - 100,
            taskbar.top,
            100,
            bar_h,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        )
        .unwrap();
        let det = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("MatePanel"),
            w!("Mate"),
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
        let chart = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w!("MateChart"),
            w!("Mate"),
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

        let theme = Theme::current();

        let gfx = Gfx::new().unwrap();
        let icon = tray_icon(&gfx);
        let dpi = 96.0 * scale;
        let app = App {
            bar_s: Surface::new(&gfx, dpi),
            det_s: Surface::new(&gfx, dpi),
            chart_s: Surface::new(&gfx, dpi),
            chart,
            chart_for: None,
            hover_rows: Vec::new(),
            gfx,
            bar,
            det,
            scale,
            taskbar,
            work,
            theme,
            cfg,
            icon,
            slots,
            bar_right,
            bar_x: bar_right - 100,
            bar_w: 100,
            bar_h,
            hover: None,
            drag: None,
            anim: HashMap::new(),
            day: Date::today(),
            panel_for: None,
            det_hover: None,
            targets: Vec::new(),
        };
        APP.with(|a| *a.borrow_mut() = Some(app));

        let _ = Shell_NotifyIconW(NIM_ADD, &tray_data(bar, icon));
        with_app(|a| {
            for i in a.enabled() {
                a.call(i, |w, c| w.start(c));
            }
            a.render_bar();
            a.save_config(); // deja widgets.json completo con los valores por defecto
        });
        SetTimer(bar, T_TOPMOST, 1000, None);
        SetTimer(bar, T_DAY, 60_000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
