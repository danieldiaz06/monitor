#![cfg_attr(not(test), windows_subsystem = "windows")]

mod actualizar;
mod ajustes;
mod composicion;
mod datos;
mod medida;

#[cfg(windows)]
mod compartir;
#[cfg(windows)]
mod fps;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod sensores;
#[cfg(target_os = "linux")]
#[path = "linux/fps.rs"]
mod fps;
#[cfg(target_os = "linux")]
#[path = "linux/panel.rs"]
mod panel;
#[cfg(target_os = "linux")]
#[path = "linux/sensores.rs"]
mod sensores;

use datos::{Compartido, Config};
use std::sync::Arc;
use std::sync::atomic::Ordering;
#[cfg(windows)]
use windows::{
    Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    Win32::System::Threading::CreateMutexW,
    Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW},
    Win32::UI::WindowsAndMessaging::*,
    core::{HSTRING, PCWSTR, w},
};

pub const TITULO: &str = "Monitor de rendimiento";

#[cfg(windows)]
/// Vuelve a abrir la app con permisos de administrador. Devuelve `false` si no se aceptan.
fn elevar(de_fondo: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let argumentos = if de_fondo { w!("--fondo") } else { PCWSTR::null() };
    let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), argumentos, PCWSTR::null(), SW_SHOWNORMAL) };
    r.0 as usize > 32
}

/// Icono de la ventana: tres barras con los colores de los componentes.
fn icono() -> eframe::egui::IconData {
    const N: usize = 32;
    let mut rgba = vec![0; N * N * 4];
    for (x0, alto, color) in [(3, 13, [0x7B, 0xD8, 0x8F]), (12, 26, [0xFF, 0xC8, 0x57]), (21, 19, [0x6C, 0xB6, 0xFF])] {
        for y in N - 3 - alto..N - 3 {
            for x in x0..x0 + 7 {
                let i = (y * N + x) * 4;
                rgba[i..i + 3].copy_from_slice(&color);
                rgba[i + 3] = 255;
            }
        }
    }
    eframe::egui::IconData { rgba, width: N as u32, height: N as u32 }
}

/// Permisos y una sola copia abierta. `false` si esta tiene que terminar.
#[cfg(windows)]
fn preparar(de_fondo: bool) -> bool {
    // Los FPS y la temperatura de la CPU solo se pueden leer como administrador.
    let limitado = std::env::args().any(|a| a == "--sin-admin");
    if !limitado && !unsafe { IsUserAnAdmin() }.as_bool() && elevar(de_fondo) {
        return false;
    }

    let mutex = unsafe { CreateMutexW(None, false, w!("MonitorDeRendimiento")) };
    if mutex.is_err() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if de_fondo {
            return false;
        }
        unsafe {
            if let Ok(h) = FindWindowW(None, &HSTRING::from(TITULO)) {
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
            }
        }
        return false;
    }
    true
}

/// En Linux no hacen falta permisos; la copia única se consigue con el nombre del panel en X11.
#[cfg(target_os = "linux")]
fn preparar(_: bool) -> bool {
    if panel::ya_abierto() {
        eprintln!("Monitor ya está abierto.");
        return false;
    }
    true
}

fn main() -> eframe::Result {
    // Con los ajustes minimizados: así la abre Juegos.
    let de_fondo = std::env::args().any(|a| a == "--fondo");
    #[cfg(target_os = "linux")]
    if std::env::args().any(|a| a == "--leer") {
        sensores::escribir_lecturas();
        return Ok(());
    }
    if !preparar(de_fondo) {
        return Ok(());
    }
    actualizar::iniciar();

    let datos = Arc::new(Compartido::nuevo(Config::cargar()));
    let d = datos.clone();
    let lector = std::thread::spawn(move || sensores::bucle(&d));
    let d = datos.clone();
    let panel = std::thread::spawn(move || panel::ejecutar(d));

    let opciones = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([410.0, 820.0])
            .with_min_inner_size([360.0, 360.0])
            .with_active(!de_fondo)
            .with_icon(icono()),
        ..Default::default()
    };
    let d = datos.clone();
    let r = eframe::run_native(TITULO, opciones, Box::new(move |cc| Ok(Box::new(ajustes::Ajustes::nuevo(cc, d, de_fondo)))));

    // Se espera al lector porque al terminar cierra la sesión de eventos de Windows.
    datos.salir.store(true, Ordering::Release);
    let _ = lector.join();
    let _ = panel.join();
    r
}
