//! Dibujo: Direct2D (por software) + DirectWrite sobre un bitmap con alfa,
//! presentado con UpdateLayeredWindow (transparencia por pixel).

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE, TRUE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO, ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{Result, w};

pub use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget as RenderTarget;

pub fn rgb(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 255) as f32 / 255.0,
        g: ((hex >> 8) & 255) as f32 / 255.0,
        b: (hex & 255) as f32 / 255.0,
        a,
    }
}

pub struct Gfx {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    fmts: RefCell<HashMap<(u32, bool), IDWriteTextFormat>>,
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Gfx { d2d, dw, fmts: RefCell::new(HashMap::new()) })
        }
    }

    fn format(&self, size: f32, bold: bool) -> IDWriteTextFormat {
        let key = ((size * 10.0) as u32, bold);
        if let Some(f) = self.fmts.borrow().get(&key) {
            return f.clone();
        }
        let f = unsafe {
            let f = self
                .dw
                .CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("es-ar"),
                )
                .unwrap();
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            f
        };
        self.fmts.borrow_mut().insert(key, f.clone());
        f
    }

    fn layout(&self, text: &str, size: f32, bold: bool) -> (IDWriteTextLayout, f32, f32) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let l = self.dw.CreateTextLayout(&wide, &self.format(size, bold), 4000.0, 1000.0).unwrap();
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = l.GetMetrics(&mut m);
            (l, m.widthIncludingTrailingWhitespace, m.height)
        }
    }

    pub fn measure(&self, text: &str, size: f32, bold: bool) -> (f32, f32) {
        let (_, w, h) = self.layout(text, size, bold);
        (w, h)
    }

    /// Recorta `text` con "…" para que no supere `max_w`.
    pub fn fit(&self, text: &str, size: f32, bold: bool, max_w: f32) -> String {
        if self.measure(text, size, bold).0 <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut n = chars.len();
        while n > 0 {
            n -= 1;
            let s = format!("{}…", chars[..n].iter().collect::<String>().trim_end());
            if self.measure(&s, size, bold).0 <= max_w {
                return s;
            }
        }
        "…".into()
    }

    /// Dibuja texto con la esquina superior izquierda en (x, y). Devuelve (ancho, alto).
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, rt: &RenderTarget, text: &str, size: f32, bold: bool, x: f32, y: f32, color: u32, a: f32) -> (f32, f32) {
        let (l, w, h) = self.layout(text, size, bold);
        let b = brush(rt, color, a);
        unsafe { rt.DrawTextLayout(D2D_POINT_2F { x, y }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE) };
        (w, h)
    }

    /// Texto alineado a la derecha en `right`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_right(&self, rt: &RenderTarget, text: &str, size: f32, bold: bool, right: f32, y: f32, color: u32, a: f32) {
        let (l, w, _) = self.layout(text, size, bold);
        let b = brush(rt, color, a);
        unsafe { rt.DrawTextLayout(D2D_POINT_2F { x: right - w, y }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE) };
    }

    /// Dibuja en un lienzo de px x px y devuelve los pixeles BGRA (alfa premultiplicado),
    /// de arriba hacia abajo. Se usa para generar el .ico del programa.
    pub fn render_pixels(&self, px: i32, draw: impl FnOnce(&RenderTarget, f32)) -> Vec<u8> {
        let mut s = Surface::new(self, 96.0);
        let rt = s.begin(px, px);
        draw(&rt, px as f32);
        unsafe {
            let _ = s.rt.EndDraw(None, None);
            let _ = GdiFlush();
            std::slice::from_raw_parts(s.bits as *const u8, (px * px * 4) as usize).to_vec()
        }
    }

    /// Icono (por ejemplo para la bandeja del sistema) dibujado con Direct2D.
    pub fn make_icon(&self, px: i32, draw: impl FnOnce(&RenderTarget, f32)) -> HICON {
        let mut s = Surface::new(self, 96.0);
        let rt = s.begin(px, px);
        draw(&rt, px as f32);
        unsafe {
            let _ = s.rt.EndDraw(None, None);
            let mask = CreateBitmap(px, px, 1, 1, None);
            let info = ICONINFO { fIcon: TRUE, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: s.bmp };
            let icon = CreateIconIndirect(&info).unwrap_or_default();
            let _ = DeleteObject(mask);
            icon
        }
    }
}

pub fn brush(rt: &RenderTarget, color: u32, a: f32) -> ID2D1SolidColorBrush {
    unsafe { rt.CreateSolidColorBrush(&rgb(color, a), None).unwrap() }
}

fn rrect(l: f32, t: f32, r: f32, b: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: l, top: t, right: r, bottom: b }, radiusX: radius, radiusY: radius }
}

#[allow(clippy::too_many_arguments)]
pub fn fill_round(rt: &RenderTarget, l: f32, t: f32, r: f32, b: f32, radius: f32, color: u32, a: f32) {
    unsafe { rt.FillRoundedRectangle(&rrect(l, t, r, b, radius), &brush(rt, color, a)) };
}

#[allow(clippy::too_many_arguments)]
pub fn stroke_round(rt: &RenderTarget, l: f32, t: f32, r: f32, b: f32, radius: f32, color: u32, a: f32) {
    unsafe { rt.DrawRoundedRectangle(&rrect(l, t, r, b, radius), &brush(rt, color, a), 1.0, None) };
}

#[allow(clippy::too_many_arguments)]
pub fn line(rt: &RenderTarget, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: u32, a: f32) {
    unsafe { rt.DrawLine(D2D_POINT_2F { x: x1, y: y1 }, D2D_POINT_2F { x: x2, y: y2 }, &brush(rt, color, a), width, None) };
}

pub fn dot(rt: &RenderTarget, x: f32, y: f32, r: f32, color: u32, a: f32) {
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: r, radiusY: r };
    unsafe { rt.FillEllipse(&e, &brush(rt, color, a)) };
}

pub fn fill_rect(rt: &RenderTarget, l: f32, t: f32, r: f32, b: f32, color: u32, a: f32) {
    unsafe { rt.FillRectangle(&D2D_RECT_F { left: l, top: t, right: r, bottom: b }, &brush(rt, color, a)) };
}

/// Bitmap de 32 bits en memoria + render target de Direct2D por software.
pub struct Surface {
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut std::ffi::c_void,
    pub w: i32,
    pub h: i32,
    rt: ID2D1DCRenderTarget,
}

impl Surface {
    pub fn new(g: &Gfx, dpi: f32) -> Surface {
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, // sin GPU: menos memoria
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: dpi,
                dpiY: dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = g.d2d.CreateDCRenderTarget(&props).unwrap();
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); // fondo transparente
            Surface { mem: CreateCompatibleDC(HDC::default()), bmp: HBITMAP::default(), old: HGDIOBJ::default(), bits: std::ptr::null_mut(), w: 0, h: 0, rt }
        }
    }

    /// Prepara un lienzo de w x h pixeles (fisicos). Se dibuja en DIP.
    pub fn begin(&mut self, w: i32, h: i32) -> RenderTarget {
        unsafe {
            if w != self.w || h != self.h {
                if !self.bmp.is_invalid() {
                    SelectObject(self.mem, self.old);
                    let _ = DeleteObject(self.bmp);
                }
                let bi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                self.bmp = CreateDIBSection(self.mem, &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
                self.bits = bits;
                self.old = SelectObject(self.mem, self.bmp);
                self.w = w;
                self.h = h;
            }
            self.rt.BindDC(self.mem, &RECT { left: 0, top: 0, right: w, bottom: h }).unwrap();
            self.rt.BeginDraw();
            self.rt.Clear(Some(&rgb(0, 0.0)));
            self.rt.clone().into()
        }
    }

    /// Termina el dibujo y lo muestra en la ventana. `pos` = nueva posicion (o None para no moverla).
    pub fn end(&self, hwnd: HWND, pos: Option<POINT>) {
        unsafe {
            let _ = self.rt.EndDraw(None, None);
            let size = SIZE { cx: self.w, cy: self.h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(
                hwnd,
                HDC::default(),
                pos.as_ref().map(|p| p as *const POINT),
                Some(&size as *const SIZE),
                self.mem,
                Some(&src as *const POINT),
                COLORREF(0),
                Some(&blend as *const BLENDFUNCTION),
                ULW_ALPHA,
            );
        }
    }
}
