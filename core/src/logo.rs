//! Logo de Mate: un mate celeste con el sol de la bandera, la virola blanca,
//! la yerba y la bombilla. Se dibuja con Direct2D a cualquier tamano, para la
//! bandeja del sistema y para el icono del .exe (ver `tools/icono`).

use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;

use crate::gfx::{Gfx, RenderTarget, brush, fill_round, line, stroke_round};

const CELESTE: u32 = 0x74ACDF;
const BORDE: u32 = 0x24578A;
const BLANCO: u32 = 0xF5F7FA;
const YERBA: u32 = 0x5DAA3A;
const SOL: u32 = 0xF6B40E;
const METAL: u32 = 0xC9CED6;

fn ellipse(rt: &RenderTarget, x: f32, y: f32, rx: f32, ry: f32, fill: u32, stroke: Option<(u32, f32)>) {
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: rx, radiusY: ry };
    unsafe {
        rt.FillEllipse(&e, &brush(rt, fill, 1.0));
        if let Some((c, w)) = stroke {
            rt.DrawEllipse(&e, &brush(rt, c, 1.0), w, None);
        }
    }
}

/// Dibuja el logo en un cuadrado de `s` x `s` (en las unidades del render target).
pub fn draw_mate(rt: &RenderTarget, s: f32) {
    let u = s / 32.0; // diseno en una grilla de 32 x 32
    let w = (1.2 * u).max(1.0); // borde: al menos 1 pixel, para que se vea sobre barras claras y oscuras

    // bombilla (atras): desde la yerba hacia arriba a la derecha
    line(rt, 16.5 * u, 9.0 * u, 26.0 * u, 2.6 * u, (2.6 * u).max(1.5), BORDE, 1.0);
    line(rt, 16.5 * u, 9.0 * u, 26.0 * u, 2.6 * u, (1.6 * u).max(1.0), METAL, 1.0);
    ellipse(rt, 27.0 * u, 2.2 * u, 2.0 * u, 1.5 * u, METAL, Some((BORDE, w * 0.8)));

    // cuerpo del mate
    ellipse(rt, 14.5 * u, 20.6 * u, 12.6 * u, 10.4 * u, CELESTE, Some((BORDE, w)));

    // sol de mayo
    let (cx, cy) = (14.5 * u, 21.5 * u);
    if s >= 28.0 {
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            let (c, sn) = (a.cos(), a.sin());
            line(rt, cx + c * 4.2 * u, cy + sn * 4.2 * u, cx + c * 6.4 * u, cy + sn * 6.4 * u, 1.3 * u, SOL, 1.0);
        }
        ellipse(rt, cx, cy, 3.4 * u, 3.4 * u, SOL, None);
    } else {
        ellipse(rt, cx, cy, 4.2 * u, 4.2 * u, SOL, None);
    }

    // virola (aro blanco) y yerba
    ellipse(rt, 14.5 * u, 8.6 * u, 7.2 * u, 2.4 * u, YERBA, Some((BORDE, w * 0.8)));
    fill_round(rt, 5.5 * u, 8.8 * u, 23.5 * u, 13.2 * u, 2.0 * u, BLANCO, 1.0);
    stroke_round(rt, 5.5 * u, 8.8 * u, 23.5 * u, 13.2 * u, 2.0 * u, BORDE, 1.0);
}

/// Archivo .ico con el logo en varios tamanos (bitmaps de 32 bits con alfa).
/// Devuelve (archivo .ico completo, imagenes sueltas por tamano) para poder
/// escribirlo en disco o como recurso RT_ICON / RT_GROUP_ICON de un .exe.
pub fn mate_ico(g: &Gfx, sizes: &[i32]) -> (Vec<u8>, Vec<(i32, Vec<u8>)>) {
    let images: Vec<(i32, Vec<u8>)> = sizes.iter().map(|&px| (px, ico_bitmap(px, &g.render_pixels(px, draw_mate)))).collect();
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (px, data) in &images {
        ico.extend_from_slice(&dir_entry(*px, data.len()));
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &images {
        ico.extend_from_slice(data);
    }
    (ico, images)
}

/// Comienzo de una entrada de directorio de icono (ancho, alto, colores, reservado,
/// planos, bits, tamano): 12 bytes, igual en el .ico y en RT_GROUP_ICON.
pub fn dir_entry(px: i32, len: usize) -> Vec<u8> {
    let d = if px >= 256 { 0 } else { px as u8 };
    let mut v = vec![d, d, 0, 0];
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    v.extend_from_slice(&(len as u32).to_le_bytes());
    v
}

/// Imagen de icono: BITMAPINFOHEADER + BGRA de abajo hacia arriba (alfa sin premultiplicar) + mascara AND vacia.
fn ico_bitmap(px: i32, premul: &[u8]) -> Vec<u8> {
    let n = px as usize;
    let mask_row = n.div_ceil(32) * 4;
    let mut v = Vec::with_capacity(40 + n * n * 4 + mask_row * n);
    for x in [40u32, px as u32, (px * 2) as u32] {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    v.extend_from_slice(&[0u8; 24]); // compresion, tamano, resoluciones, colores
    for y in (0..n).rev() {
        for x in 0..n {
            let p = &premul[(y * n + x) * 4..][..4];
            let a = p[3] as u32;
            let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
            v.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), p[3]]);
        }
    }
    v.resize(v.len() + mask_row * n, 0);
    v
}
