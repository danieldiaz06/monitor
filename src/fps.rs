//! FPS a partir de los eventos que Windows emite cada vez que un programa presenta un fotograma (ETW).
//! No se inyecta nada en el juego. Escuchar estos eventos requiere permisos de administrador.

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::core::{GUID, PCWSTR, PWSTR, w};

const SESION: PCWSTR = w!("MonitorFPS");
const DXGI: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
const D3D9: GUID = GUID::from_u128(0x783aca0a_790e_4d7f_8451_aa850511c6b9);
const DXGKRNL: GUID = GUID::from_u128(0x802ec45a_1e99_4b83_9920_87c98277ba9d);

const SEGUNDO: i64 = 10_000_000; // en unidades de 100 ns
const HISTORIAL: i64 = 10 * SEGUNDO;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Origen {
    /// DirectX 9 a 12, por cadena de imágenes.
    Directx(u64),
    /// Núcleo gráfico: cubre Vulkan y OpenGL, que no pasan por los otros.
    Nucleo,
}

#[derive(Default)]
struct Registro(HashMap<(u32, Origen), VecDeque<i64>>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Medida {
    pub fps: f64,
    pub ms: f64,
    pub uno_bajo: Option<f64>,
}

fn medir(tiempos: &VecDeque<i64>, ahora: i64) -> Option<Medida> {
    let mut t: Vec<i64> = tiempos.iter().copied().filter(|t| ahora - t <= HISTORIAL).collect();
    t.sort_unstable();
    let ultimo = *t.last()?;
    if ahora - ultimo > SEGUNDO * 3 / 2 {
        return None;
    }
    let recientes = &t[t.partition_point(|&x| x < ultimo - SEGUNDO)..];
    let duracion = ultimo - recientes[0];
    if recientes.len() < 2 || duracion <= 0 {
        return None;
    }
    let fps = (recientes.len() - 1) as f64 * SEGUNDO as f64 / duracion as f64;
    let mut saltos: Vec<i64> = t.windows(2).map(|p| p[1] - p[0]).collect();
    saltos.sort_unstable();
    let uno_bajo = (saltos.len() >= 100)
        .then(|| saltos[saltos.len() * 99 / 100].max(1))
        .map(|s| SEGUNDO as f64 / s as f64);
    Some(Medida { fps, ms: 1000.0 / fps, uno_bajo })
}

impl Registro {
    fn anotar(&mut self, pid: u32, origen: Origen, t: i64) {
        let cola = self.0.entry((pid, origen)).or_default();
        cola.push_back(t);
        while cola.front().is_some_and(|&p| t - p > HISTORIAL) {
            cola.pop_front();
        }
    }

    fn medir(&mut self, pid: u32, ahora: i64) -> Option<Medida> {
        self.0.retain(|_, c| c.back().is_some_and(|&t| ahora - t < HISTORIAL));
        let mejor = |nucleo: bool| {
            self.0
                .iter()
                .filter(|((p, o), _)| *p == pid && (*o == Origen::Nucleo) == nucleo)
                .filter_map(|(_, c)| medir(c, ahora))
                .max_by(|a, b| a.fps.total_cmp(&b.fps))
        };
        mejor(false).or_else(|| mejor(true))
    }
}

type Estado = Mutex<Registro>;

unsafe extern "system" fn al_recibir(evento: *mut EVENT_RECORD) {
    let e = unsafe { &*evento };
    let cab = &e.EventHeader;
    // Todos los eventos usados empiezan por un puntero; en DXGI y D3D9 le siguen las opciones.
    let datos = if e.UserData.is_null() {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(e.UserData as *const u8, e.UserDataLength as usize) }
    };
    let ancho = if cab.Flags as u32 & EVENT_HEADER_FLAG_32_BIT_HEADER != 0 { 4 } else { 8 };
    let entero = |d: &[u8]| d.iter().rev().fold(0u64, |a, &b| a << 8 | b as u64);
    let cadena = datos.get(..ancho).map_or(0, entero);

    let origen = if cab.ProviderId == DXGI {
        const PRESENT_TEST: u64 = 1; // comprueba el estado, no muestra ningún fotograma
        if datos.get(ancho..ancho + 4).map_or(0, entero) & PRESENT_TEST != 0 {
            return;
        }
        Origen::Directx(cadena)
    } else if cab.ProviderId == D3D9 {
        Origen::Directx(cadena)
    } else if cab.ProviderId == DXGKRNL {
        Origen::Nucleo
    } else {
        return;
    };
    let estado = unsafe { &*(e.UserContext as *const Estado) };
    if let Ok(mut r) = estado.lock() {
        r.anotar(cab.ProcessId, origen, cab.TimeStamp);
    }
}

#[repr(C)]
struct Propiedades {
    base: EVENT_TRACE_PROPERTIES,
    nombre: [u16; 64],
}

fn propiedades() -> Propiedades {
    let mut p = Propiedades { base: Default::default(), nombre: [0; 64] };
    p.base.Wnode.BufferSize = size_of::<Propiedades>() as u32;
    p.base.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    p.base.Wnode.ClientContext = 1; // reloj QPC
    p.base.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    p.base.BufferSize = 64;
    p.base.FlushTimer = 1;
    p.base.LoggerNameOffset = std::mem::offset_of!(Propiedades, nombre) as u32;
    p
}

fn controlar(orden: EVENT_TRACE_CONTROL) {
    let mut p = propiedades();
    unsafe {
        let _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), SESION, &mut p.base, orden);
    }
}

fn activar(sesion: CONTROLTRACE_HANDLE, proveedor: &GUID, clave: u64, ids: &[u16]) -> bool {
    // EVENT_FILTER_EVENT_ID: incluir (u8), reservado (u8), cantidad (u16) y los identificadores.
    let mut filtro: Vec<u16> = vec![1, ids.len() as u16];
    filtro.extend_from_slice(ids);
    let mut descriptor = EVENT_FILTER_DESCRIPTOR {
        Ptr: filtro.as_ptr() as u64,
        Size: (filtro.len() * 2) as u32,
        Type: EVENT_FILTER_TYPE_EVENT_ID,
    };
    let parametros = ENABLE_TRACE_PARAMETERS {
        Version: ENABLE_TRACE_PARAMETERS_VERSION_2,
        EnableFilterDesc: &mut descriptor,
        FilterDescCount: 1,
        ..Default::default()
    };
    unsafe {
        EnableTraceEx2(
            sesion,
            proveedor,
            EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
            TRACE_LEVEL_INFORMATION as u8,
            clave,
            0,
            0,
            Some(&parametros),
        ) == ERROR_SUCCESS
    }
}

pub struct Contador {
    estado: Arc<Estado>,
    hilo: Option<std::thread::JoinHandle<()>>,
}

impl Contador {
    pub fn iniciar() -> Result<Self, String> {
        // Si la app se cerró a la fuerza, la sesión anterior sigue viva en Windows.
        controlar(EVENT_TRACE_CONTROL_STOP);

        let mut p = propiedades();
        let mut sesion = CONTROLTRACE_HANDLE::default();
        let r = unsafe { StartTraceW(&mut sesion, SESION, &mut p.base) };
        if r == ERROR_ACCESS_DENIED {
            return Err("Para medir los FPS hay que abrir la app como administrador.".into());
        } else if r != ERROR_SUCCESS {
            return Err(format!("Windows no deja medir los FPS (error {}).", r.0));
        }
        let dxgi = activar(sesion, &DXGI, 0x2, &[42, 55]);
        let d3d9 = activar(sesion, &D3D9, 0x2, &[1]);
        let nucleo = activar(sesion, &DXGKRNL, 0x800_0000, &[184]);
        if !(dxgi || d3d9 || nucleo) {
            controlar(EVENT_TRACE_CONTROL_STOP);
            return Err("Windows no deja escuchar los eventos de la gráfica.".into());
        }

        let estado: Arc<Estado> = Arc::default();
        let del_hilo = estado.clone();
        let hilo = std::thread::spawn(move || unsafe {
            let mut registro = EVENT_TRACE_LOGFILEW {
                LoggerName: PWSTR(SESION.0 as *mut u16),
                Context: Arc::as_ptr(&del_hilo) as *mut c_void,
                ..Default::default()
            };
            registro.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            registro.Anonymous2.EventRecordCallback = Some(al_recibir);
            let h = OpenTraceW(&mut registro);
            if h.Value != u64::MAX {
                // No vuelve hasta que se detiene la sesión.
                let _ = ProcessTrace(&[h], None, None);
                let _ = CloseTrace(h);
            }
        });
        Ok(Self { estado, hilo: Some(hilo) })
    }

    pub fn medir(&self, pid: u32) -> Option<Medida> {
        controlar(EVENT_TRACE_CONTROL_FLUSH);
        // El vaciado llega al otro hilo con un pequeño retraso.
        std::thread::sleep(std::time::Duration::from_millis(15));
        let f = unsafe { GetSystemTimePreciseAsFileTime() };
        let ahora = (f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64;
        self.estado.lock().ok()?.medir(pid, ahora)
    }
}

impl Drop for Contador {
    fn drop(&mut self) {
        controlar(EVENT_TRACE_CONTROL_STOP);
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn constante(fps: i64, segundos: i64) -> VecDeque<i64> {
        (0..=fps * segundos).map(|i| i * SEGUNDO / fps).collect()
    }

    #[test]
    fn ritmo_constante() {
        let m = medir(&constante(60, 5), 5 * SEGUNDO).unwrap();
        assert!((m.fps - 60.0).abs() < 0.5, "{m:?}");
        assert!((m.ms - 16.67).abs() < 0.2);
        assert!((m.uno_bajo.unwrap() - 60.0).abs() < 0.5);
    }

    #[test]
    fn sin_fotogramas_recientes_no_hay_medida() {
        assert_eq!(medir(&constante(60, 1), 4 * SEGUNDO), None);
        assert_eq!(medir(&VecDeque::new(), 0), None);
    }

    #[test]
    fn directx_manda_sobre_el_nucleo() {
        let mut r = Registro::default();
        for t in constante(60, 2) {
            r.anotar(7, Origen::Directx(1), t);
        }
        for t in constante(144, 2) {
            r.anotar(7, Origen::Nucleo, t);
            r.anotar(8, Origen::Nucleo, t);
        }
        assert!((r.medir(7, 2 * SEGUNDO).unwrap().fps - 60.0).abs() < 0.5);
        assert!((r.medir(8, 2 * SEGUNDO).unwrap().fps - 144.0).abs() < 1.0);
        assert_eq!(r.medir(9, 2 * SEGUNDO), None);
    }

    /// Mide un programa real. Necesita administrador y el número de proceso en MONITOR_PID:
    /// `cargo test -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn programa_real() {
        let pid = std::env::var("MONITOR_PID").unwrap().parse().unwrap();
        let c = Contador::iniciar().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(4));
        let m = c.medir(pid);
        println!("{m:?}");
        let r = c.estado.lock().unwrap();
        println!("DirectX: {}", r.0.keys().any(|k| k.0 == pid && k.1 != Origen::Nucleo));
        assert!(m.is_some());
    }
}
