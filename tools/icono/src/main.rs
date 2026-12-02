//! Genera el logo de Mate como .ico y lo graba como icono de un .exe.
//!
//!     icono <salida.ico> [programa.exe]
//!
//! El toolchain GNU liviano no trae compilador de recursos (windres), asi que el icono
//! se agrega despues de compilar con la API de Windows UpdateResource.

use widgets_core::gfx::Gfx;
use widgets_core::logo::{dir_entry, mate_ico};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::LibraryLoader::{BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW};
use windows::core::{HSTRING, PCWSTR};

const SIZES: [i32; 8] = [16, 20, 24, 32, 40, 48, 64, 128];
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn int_resource(n: u16) -> PCWSTR {
    PCWSTR(n as usize as *const u16)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(ico_path) = args.get(1) else {
        eprintln!("uso: icono <salida.ico> [programa.exe]");
        std::process::exit(2);
    };
    let g = Gfx::new().expect("Direct2D");
    let (ico, images) = mate_ico(&g, &SIZES);
    std::fs::write(ico_path, &ico).expect("no se pudo escribir el .ico");
    println!("icono: {ico_path} ({} KB)", ico.len() / 1024);

    let Some(exe) = args.get(2) else { return };
    // RT_GROUP_ICON: encabezado + una entrada de 14 bytes por imagen (la ultima parte es el id del RT_ICON)
    let mut group = vec![0, 0, 1, 0];
    group.extend_from_slice(&(images.len() as u16).to_le_bytes());
    for (i, (px, data)) in images.iter().enumerate() {
        group.extend_from_slice(&dir_entry(*px, data.len()));
        group.extend_from_slice(&(i as u16 + 1).to_le_bytes());
    }
    unsafe {
        let h = BeginUpdateResourceW(&HSTRING::from(exe.as_str()), false).expect("no se pudo abrir el .exe");
        for (i, (_, data)) in images.iter().enumerate() {
            UpdateResourceW(h, int_resource(RT_ICON), int_resource(i as u16 + 1), 0, Some(data.as_ptr() as *const _), data.len() as u32)
                .expect("RT_ICON");
        }
        UpdateResourceW(h, int_resource(RT_GROUP_ICON), int_resource(1), 0, Some(group.as_ptr() as *const _), group.len() as u32)
            .expect("RT_GROUP_ICON");
        EndUpdateResourceW(h, BOOL(0)).expect("no se pudo grabar el .exe");
    }
    println!("icono: grabado en {exe}");
}
