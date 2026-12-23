//! Lecturas publicadas en memoria compartida, para que otra app (Juegos) las muestre sin permisos de administrador.
//!
//! Formato de `Local\MonitorLecturas`: contador u32 (impar mientras se escribe), longitud u32 y texto UTF-8 con una
//! línea `Metrica=valor` por dato.

use crate::datos::Lecturas;
use std::fmt::Write;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HLOCAL, HWND, INVALID_HANDLE_VALUE, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Memory::*;
use windows::Win32::UI::WindowsAndMessaging::GetPropW;
use windows::core::{PCWSTR, w};

const TAMANO: usize = 4096;
const CABECERA: usize = 8;

/// Lo que pide la ventana activa con la propiedad `MonitorIntegrado`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Integracion {
    Ninguna,
    /// Ya enseña los datos ella misma: sobra el panel.
    SinPanel,
    /// Además quiere todas las métricas, no solo las elegidas.
    Todo,
}

pub fn integracion(ventana: HWND) -> Integracion {
    match unsafe { GetPropW(ventana, w!("MonitorIntegrado")) }.0 as usize {
        0 => Integracion::Ninguna,
        2 => Integracion::Todo,
        _ => Integracion::SinPanel,
    }
}

pub fn texto(l: &Lecturas) -> String {
    let mut t = String::new();
    for (m, v) in l {
        let _ = writeln!(t, "{m:?}={v:.2}");
    }
    t
}

pub struct Publicador {
    mapa: HANDLE,
    vista: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl Publicador {
    pub fn nuevo() -> Option<Self> {
        Self::con_nombre(w!("Local\\MonitorLecturas"))
    }

    fn con_nombre(nombre: PCWSTR) -> Option<Self> {
        unsafe {
            // Los usuarios con sesión iniciada solo pueden leer.
            let mut sd = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:P(A;;GR;;;IU)(A;;GA;;;OW)(A;;GA;;;BA)"), SDDL_REVISION_1, &mut sd, None)
                .ok()?;
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
            let mapa = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&sa), PAGE_READWRITE, 0, TAMANO as u32, nombre);
            // Si ya existía, lo ha creado otro programa y no es de fiar.
            let ajeno = GetLastError() == ERROR_ALREADY_EXISTS;
            LocalFree(Some(HLOCAL(sd.0)));
            let mapa = mapa.ok()?;
            let vista = if ajeno { Default::default() } else { MapViewOfFile(mapa, FILE_MAP_WRITE, 0, 0, TAMANO) };
            if vista.Value.is_null() {
                let _ = CloseHandle(mapa);
                return None;
            }
            Some(Self { mapa, vista })
        }
    }

    pub fn publicar(&self, l: &Lecturas) {
        let t = texto(l);
        let n = t.len().min(TAMANO - CABECERA);
        unsafe {
            let base = self.vista.Value as *mut u8;
            let contador = &*(base as *const AtomicU32);
            contador.fetch_add(1, Ordering::SeqCst);
            (*(base.add(4) as *const AtomicU32)).store(n as u32, Ordering::SeqCst);
            std::ptr::copy_nonoverlapping(t.as_ptr(), base.add(CABECERA), n);
            contador.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl Drop for Publicador {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.vista);
            let _ = CloseHandle(self.mapa);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::datos::Metrica;

    #[test]
    fn se_publica_y_no_se_acepta_un_mapa_ajeno() {
        let nombre = w!("Local\\MonitorLecturasPrueba");
        let p = Publicador::con_nombre(nombre).unwrap();
        assert!(Publicador::con_nombre(nombre).is_none());
        p.publicar(&[(Metrica::GpuTemp, 61.0), (Metrica::RamGb, 7.25)].into());
        let bytes = unsafe { std::slice::from_raw_parts(p.vista.Value as *const u8, TAMANO) };
        let n = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert_eq!(bytes[0], 2);
        assert_eq!(std::str::from_utf8(&bytes[8..8 + n]).unwrap(), "GpuTemp=61.00\nRamGb=7.25\n");
    }
}
