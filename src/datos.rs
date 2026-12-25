//! Métricas disponibles, configuración y estado compartido entre hilos.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Metrica {
    Fps,
    Fotograma,
    UnoBajo,
    CpuTemp,
    CpuUso,
    CpuMhz,
    GpuTemp,
    GpuUso,
    GpuMhz,
    GpuVatios,
    GpuVram,
    RamPct,
    RamGb,
    DiscoTemp,
    DiscoUso,
}

pub struct Grupo {
    pub etiqueta: &'static str,
    pub nombre: &'static str,
    pub color: u32,
    pub metricas: &'static [Metrica],
}

use Metrica::*;

pub const GRUPOS: &[Grupo] = &[
    Grupo { etiqueta: "FPS", nombre: "Fotogramas", color: 0xFFC857, metricas: &[Fps, Fotograma, UnoBajo] },
    Grupo { etiqueta: "GPU", nombre: "Gráfica", color: 0x7BD88F, metricas: &[GpuTemp, GpuUso, GpuMhz, GpuVatios, GpuVram] },
    Grupo { etiqueta: "CPU", nombre: "Procesador", color: 0x6CB6FF, metricas: &[CpuTemp, CpuUso, CpuMhz] },
    Grupo { etiqueta: "RAM", nombre: "Memoria", color: 0xC79BFF, metricas: &[RamPct, RamGb] },
    Grupo { etiqueta: "SSD", nombre: "Disco del sistema", color: 0xFF9E80, metricas: &[DiscoTemp, DiscoUso] },
];

impl Metrica {
    pub fn nombre(self) -> &'static str {
        match self {
            Fps => "FPS",
            Fotograma => "Tiempo por fotograma",
            UnoBajo => "1 % más bajo",
            CpuTemp | GpuTemp | DiscoTemp => "Temperatura",
            CpuUso | GpuUso | RamPct | DiscoUso => "Uso",
            CpuMhz | GpuMhz => "Frecuencia",
            GpuVatios => "Consumo",
            GpuVram => "Memoria de vídeo",
            RamGb => "Memoria ocupada",
        }
    }

    pub fn es_fps(self) -> bool {
        matches!(self, Fps | Fotograma | UnoBajo)
    }

    pub fn es_temperatura(self) -> bool {
        matches!(self, CpuTemp | GpuTemp | DiscoTemp)
    }

    pub fn formatear(self, valor: Option<f64>) -> String {
        let Some(v) = valor else { return "--".into() };
        match self {
            Fps => format!("{v:.0}"),
            Fotograma => format!("{v:.1} ms").replace('.', ","),
            UnoBajo => format!("1% {v:.0}"),
            CpuTemp | GpuTemp | DiscoTemp => format!("{v:.0} °C"),
            CpuUso | GpuUso | RamPct | DiscoUso => format!("{v:.0} %"),
            CpuMhz | GpuMhz => format!("{v:.0} MHz"),
            GpuVatios => format!("{v:.0} W"),
            GpuVram | RamGb => format!("{v:.1} GB").replace('.', ","),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Esquina {
    ArribaIzquierda,
    ArribaDerecha,
    AbajoIzquierda,
    AbajoDerecha,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub visible: bool,
    pub esquina: Esquina,
    pub tamano: f32,
    /// Opacidad del fondo, de 0 a 100.
    pub fondo: f32,
    pub intervalo_ms: u64,
    pub metricas: BTreeSet<Metrica>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            visible: true,
            esquina: Esquina::ArribaIzquierda,
            tamano: 16.0,
            fondo: 55.0,
            intervalo_ms: 1000,
            metricas: [Fps, GpuTemp, GpuUso, CpuTemp, CpuUso, RamPct].into(),
        }
    }
}

impl Config {
    fn ruta() -> Option<PathBuf> {
        #[cfg(windows)]
        let base = PathBuf::from(std::env::var_os("APPDATA")?).join("Monitor");
        #[cfg(not(windows))]
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?
            .join("monitor");
        Some(base.join("config.toml"))
    }

    /// Fecha del archivo, para enterarse de los cambios que hace otra app.
    pub fn fecha() -> Option<SystemTime> {
        std::fs::metadata(Self::ruta()?).ok()?.modified().ok()
    }

    pub fn cargar() -> Self {
        Self::leer().unwrap_or_default()
    }

    /// `None` si el archivo no existe o no se entiende.
    pub fn leer() -> Option<Self> {
        let mut c: Self = toml::from_str(&std::fs::read_to_string(Self::ruta()?).ok()?).ok()?;
        // El archivo se puede editar a mano: se acotan los valores.
        c.tamano = if c.tamano.is_finite() { c.tamano.clamp(10.0, 40.0) } else { 16.0 };
        c.fondo = if c.fondo.is_finite() { c.fondo.clamp(0.0, 100.0) } else { 55.0 };
        c.intervalo_ms = c.intervalo_ms.clamp(250, 5000);
        Some(c)
    }

    pub fn guardar(&self) -> std::io::Result<()> {
        let ruta = Self::ruta().ok_or(std::io::ErrorKind::NotFound)?;
        std::fs::create_dir_all(ruta.parent().unwrap())?;
        // Se cambia de golpe: nadie debe leerlo a medio escribir.
        let nuevo = ruta.with_extension("nuevo");
        std::fs::write(&nuevo, toml::to_string_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(nuevo, ruta)
    }
}

pub type Lecturas = BTreeMap<Metrica, f64>;

pub struct Compartido {
    pub config: Mutex<Config>,
    pub lecturas: Mutex<Lecturas>,
    /// Sube con cada cambio, para que el panel solo se redibuje cuando hace falta.
    pub version: AtomicU64,
    pub salir: AtomicBool,
    /// Motivo por el que no hay FPS, si lo hay.
    pub aviso_fps: Mutex<Option<String>>,
}

impl Compartido {
    pub fn nuevo(config: Config) -> Self {
        Self {
            config: Mutex::new(config),
            lecturas: Mutex::default(),
            version: AtomicU64::new(1),
            salir: AtomicBool::new(false),
            aviso_fps: Mutex::default(),
        }
    }

    pub fn avisar(&self) {
        self.version.fetch_add(1, Ordering::Release);
    }

    pub fn saliendo(&self) -> bool {
        self.salir.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_config_sobrevive_a_guardarse() {
        let mut c = Config::default();
        c.esquina = Esquina::AbajoDerecha;
        c.metricas.insert(DiscoTemp);
        let t = toml::to_string_pretty(&c).unwrap();
        assert_eq!(toml::from_str::<Config>(&t).unwrap(), c);
    }

    #[test]
    fn formatos() {
        assert_eq!(Fotograma.formatear(Some(6.94)), "6,9 ms");
        assert_eq!(GpuTemp.formatear(None), "--");
    }
}
