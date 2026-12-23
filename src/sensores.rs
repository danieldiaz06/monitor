//! Lectura periódica de los componentes.

use crate::compartir::{Integracion, Publicador, integracion};
use crate::datos::{Compartido, Config, GRUPOS, Lecturas, Metrica};
use crate::fps::Contador;
use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use std::collections::BTreeSet;
use std::mem::size_of;
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, HSTRING, PCWSTR, w};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
/// PDH_FMT_NOCAP100: con turbo, la CPU pasa del 100 % de su frecuencia base.
const SIN_TOPE: u32 = 0x8000;

fn temperatura_valida(t: i64) -> Option<f64> {
    (1..=125).contains(&t).then_some(t as f64)
}

// ---------- Contadores de rendimiento de Windows ----------

struct Pdh {
    consulta: PDH_HQUERY,
    uso_cpu: PDH_HCOUNTER,
    rendimiento: PDH_HCOUNTER,
    mhz_base: PDH_HCOUNTER,
    disco_libre: PDH_HCOUNTER,
}

impl Pdh {
    fn nuevo(unidad: &str) -> Option<Self> {
        unsafe {
            let mut consulta = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut consulta) != 0 {
                return None;
            }
            // Si un contador no existe se queda a cero y su lectura falla sin afectar al resto.
            let contador = |ruta: &str| {
                let mut c = PDH_HCOUNTER::default();
                PdhAddEnglishCounterW(consulta, &HSTRING::from(ruta), 0, &mut c);
                c
            };
            let p = Self {
                consulta,
                uso_cpu: contador(r"\Processor Information(_Total)\% Processor Utility"),
                rendimiento: contador(r"\Processor Information(_Total)\% Processor Performance"),
                mhz_base: contador(r"\Processor Information(_Total)\Processor Frequency"),
                disco_libre: contador(&format!(r"\LogicalDisk({unidad})\% Idle Time")),
            };
            PdhCollectQueryData(consulta);
            Some(p)
        }
    }

    fn valor(&self, c: PDH_HCOUNTER) -> Option<f64> {
        let mut v = PDH_FMT_COUNTERVALUE::default();
        unsafe {
            let r = PdhGetFormattedCounterValue(c, PDH_FMT(PDH_FMT_DOUBLE.0 | SIN_TOPE), None, &mut v);
            (r == 0 && v.CStatus <= 1).then(|| v.Anonymous.doubleValue)
        }
    }
}

// ---------- Temperatura de la CPU en portátiles Lenovo ----------

struct Lenovo {
    wmi: IWbemServices,
}

impl Lenovo {
    fn nuevo() -> windows::core::Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let localizador: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let v = BSTR::new();
            let wmi = localizador.ConnectServer(&BSTR::from(r"root\wmi"), &v, &v, &v, 0, &v, None)?;
            CoSetProxyBlanket(
                &wmi,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            Ok(Self { wmi })
        }
    }

    fn llamar(&self, clase: &str, metodo: &str, entrada: Option<(PCWSTR, i32)>, salida: PCWSTR) -> windows::core::Result<i32> {
        let vacio = || windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
        unsafe {
            let lista = self.wmi.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(format!("SELECT * FROM {clase}")),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?;
            let mut objetos = [None];
            let mut n = 0;
            lista.Next(2000, &mut objetos, &mut n).ok()?;
            let objeto: IWbemClassObject = objetos[0].take().ok_or_else(vacio)?;
            let mut ruta = VARIANT::default();
            objeto.Get(w!("__PATH"), 0, &mut ruta, None, None)?;
            let ruta = BSTR::from(ruta.to_string());

            let parametros = match entrada {
                None => None,
                Some((nombre, valor)) => {
                    let mut def = None;
                    self.wmi.GetObject(&BSTR::from(clase), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut def), None)?;
                    let mut firma = None;
                    def.ok_or_else(vacio)?.GetMethod(&HSTRING::from(metodo), 0, &mut firma, std::ptr::null_mut())?;
                    let p = firma.ok_or_else(vacio)?.SpawnInstance(0)?;
                    p.Put(nombre, 0, &VARIANT::from(valor), 0)?;
                    Some(p)
                }
            };
            let mut resultado = None;
            self.wmi.ExecMethod(
                &ruta,
                &BSTR::from(metodo),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                parametros.as_ref(),
                Some(&mut resultado),
                None,
            )?;
            let mut v = VARIANT::default();
            resultado.ok_or_else(vacio)?.Get(salida, 0, &mut v, None, None)?;
            i32::try_from(&v)
        }
    }

    /// Los modelos recientes la dan por GetFeatureValue; los anteriores, por GetCPUTemp.
    fn temp_cpu(&self) -> Option<f64> {
        const CPU: i32 = 0x0504_0000;
        self.llamar("LENOVO_OTHER_METHOD", "GetFeatureValue", Some((w!("IDs"), CPU)), w!("Value"))
            .ok()
            .and_then(|t| temperatura_valida(t as i64))
            .or_else(|| {
                let t = self.llamar("LENOVO_GAMEZONE_DATA", "GetCPUTemp", None, w!("Data")).ok()?;
                temperatura_valida(t as i64)
            })
    }
}

// ---------- Disco del sistema ----------

struct Disco(HANDLE);

impl Disco {
    fn abrir(ruta: &str) -> Option<Self> {
        unsafe {
            CreateFileW(
                &HSTRING::from(ruta),
                0, // solo consultas: no permite leer ni escribir el contenido
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
            .ok()
            .map(Self)
        }
    }

    fn del_sistema(unidad: &str) -> Option<Self> {
        let volumen = Self::abrir(&format!(r"\\.\{unidad}"))?;
        let mut n = STORAGE_DEVICE_NUMBER::default();
        unsafe {
            DeviceIoControl(
                volumen.0,
                IOCTL_STORAGE_GET_DEVICE_NUMBER,
                None,
                0,
                Some(&mut n as *mut _ as *mut _),
                size_of::<STORAGE_DEVICE_NUMBER>() as u32,
                None,
                None,
            )
            .ok()?;
        }
        Self::abrir(&format!(r"\\.\PhysicalDrive{}", n.DeviceNumber))
    }

    fn temperatura(&self) -> Option<f64> {
        let pregunta = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceTemperatureProperty,
            QueryType: PropertyStandardQuery,
            ..Default::default()
        };
        let mut r = [0u8; 512];
        let mut n = 0;
        unsafe {
            DeviceIoControl(
                self.0,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&pregunta as *const _ as *const _),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(r.as_mut_ptr() as *mut _),
                r.len() as u32,
                Some(&mut n),
                None,
            )
            .ok()?;
        }
        // STORAGE_TEMPERATURE_DATA_DESCRIPTOR: cantidad en el byte 12; primera lectura en el 24,
        // con el índice (2 bytes) y después los grados.
        if n < 28 || r[12] == 0 && r[13] == 0 {
            return None;
        }
        temperatura_valida(i16::from_le_bytes([r[26], r[27]]) as i64)
    }
}

impl Drop for Disco {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

// ---------- Gráfica NVIDIA ----------

fn abrir_nvml() -> Option<Nvml> {
    let mut b = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(Some(&mut b)) } as usize;
    // Ruta completa: con permisos de administrador no conviene buscar la DLL en otras carpetas.
    let ruta = format!(r"{}\nvml.dll", String::from_utf16_lossy(&b[..n]));
    Nvml::builder().lib_path(ruta.as_ref()).init().ok()
}

fn leer_gpu(nvml: &Nvml, l: &mut Lecturas) {
    let Ok(g) = nvml.device_by_index(0) else { return };
    let mut poner = |m, v: Option<f64>| {
        if let Some(v) = v {
            l.insert(m, v);
        }
    };
    poner(Metrica::GpuTemp, g.temperature(TemperatureSensor::Gpu).ok().map(f64::from));
    poner(Metrica::GpuUso, g.utilization_rates().ok().map(|u| u.gpu as f64));
    poner(Metrica::GpuMhz, g.clock_info(Clock::Graphics).ok().map(f64::from));
    poner(Metrica::GpuVatios, g.power_usage().ok().map(|mw| mw as f64 / 1000.0));
    poner(Metrica::GpuVram, g.memory_info().ok().map(|m| m.used as f64 / GIB));
}

// ---------- Bucle ----------

fn pid_en_primer_plano() -> Option<u32> {
    let mut pid = 0;
    let delante = unsafe { GetForegroundWindow() };
    // La app que muestra los datos quiere los FPS del juego, no los suyos.
    if integracion(delante) != Integracion::Ninguna {
        return None;
    }
    unsafe { GetWindowThreadProcessId(delante, Some(&mut pid)) };
    (pid != 0 && pid != std::process::id()).then_some(pid)
}

fn integrado() -> Integracion {
    integracion(unsafe { GetForegroundWindow() })
}

fn ajustes_a_la_vista() -> bool {
    unsafe { FindWindowW(None, &HSTRING::from(crate::TITULO)).is_ok_and(|h| !IsIconic(h).as_bool()) }
}

/// Aplica los cambios que otra app haya hecho en el archivo de configuración.
fn recargar(c: &Compartido, fecha: &mut Option<SystemTime>) -> bool {
    let actual = Config::fecha();
    if actual == *fecha {
        return false;
    }
    let mut g = c.config.lock().unwrap();
    let Some(nueva) = Config::leer() else { return false };
    *fecha = actual;
    if nueva == *g {
        return false;
    }
    *g = nueva;
    drop(g);
    c.avisar();
    true
}

pub fn bucle(c: &Compartido) {
    let publicador = Publicador::nuevo();
    let mut fecha = Config::fecha();
    let unidad = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let pdh = Pdh::nuevo(&unidad);
    let lenovo = Lenovo::nuevo().ok();
    let disco = Disco::del_sistema(&unidad);
    let nvml = abrir_nvml();
    let contador = match Contador::iniciar() {
        Ok(k) => Some(k),
        Err(e) => {
            *c.aviso_fps.lock().unwrap() = Some(e);
            None
        }
    };
    let mut pid = None;

    while !c.saliendo() {
        let inicio = Instant::now();
        let modo = integrado();
        let (pedidas, intervalo) = {
            let g = c.config.lock().unwrap();
            // Con los ajustes abiertos se lee todo; si no, solo lo elegido. Así, por ejemplo,
            // no se despierta la gráfica dedicada si no se muestra nada suyo.
            let p: BTreeSet<Metrica> = if modo == Integracion::Todo || ajustes_a_la_vista() {
                GRUPOS.iter().flat_map(|g| g.metricas).copied().collect()
            } else if g.visible || modo == Integracion::SinPanel {
                g.metricas.clone()
            } else {
                BTreeSet::new()
            };
            (p, Duration::from_millis(g.intervalo_ms))
        };
        let quiere = |ms: &[Metrica]| ms.iter().any(|m| pedidas.contains(m));
        let mut l = Lecturas::new();
        use Metrica::*;

        if let Some(p) = &pdh {
            unsafe { PdhCollectQueryData(p.consulta) };
            if let Some(v) = p.valor(p.uso_cpu) {
                l.insert(CpuUso, v.clamp(0.0, 100.0));
            }
            if let (Some(r), Some(b)) = (p.valor(p.rendimiento), p.valor(p.mhz_base)) {
                l.insert(CpuMhz, r * b / 100.0);
            }
            if let Some(v) = p.valor(p.disco_libre) {
                l.insert(DiscoUso, (100.0 - v).clamp(0.0, 100.0));
            }
        }
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
            l.insert(RamPct, m.dwMemoryLoad as f64);
            l.insert(RamGb, (m.ullTotalPhys - m.ullAvailPhys) as f64 / GIB);
        }
        if quiere(&[GpuTemp, GpuUso, GpuMhz, GpuVatios, GpuVram])
            && let Some(n) = &nvml
        {
            leer_gpu(n, &mut l);
        }
        if quiere(&[CpuTemp])
            && let Some(t) = lenovo.as_ref().and_then(Lenovo::temp_cpu)
        {
            l.insert(CpuTemp, t);
        }
        if quiere(&[DiscoTemp])
            && let Some(t) = disco.as_ref().and_then(Disco::temperatura)
        {
            l.insert(DiscoTemp, t);
        }
        // Al pasar a los ajustes se sigue midiendo el último programa.
        pid = pid_en_primer_plano().or(pid);
        if quiere(&[Fps, Fotograma, UnoBajo])
            && let (Some(k), Some(p)) = (&contador, pid)
            && let Some(m) = k.medir(p)
        {
            l.insert(Fps, m.fps);
            l.insert(Fotograma, m.ms);
            if let Some(u) = m.uno_bajo {
                l.insert(UnoBajo, u);
            }
        }

        if let Some(p) = &publicador {
            p.publicar(&l);
        }
        *c.lecturas.lock().unwrap() = l;
        c.avisar();
        while inicio.elapsed() < intervalo && !c.saliendo() {
            std::thread::sleep(Duration::from_millis(50).min(intervalo.saturating_sub(inicio.elapsed())));
            if recargar(c, &mut fecha) || integrado() != modo {
                break;
            }
        }
    }
}
