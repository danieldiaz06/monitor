//! Lectura periódica de los componentes en Linux: /proc y /sys, y `nvidia-smi` en las gráficas NVIDIA.

use crate::datos::{Compartido, Config, GRUPOS, Lecturas, Metrica};
use crate::fps::Contador;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

fn texto(p: impl AsRef<Path>) -> Option<String> {
    Some(std::fs::read_to_string(p).ok()?.trim().to_owned())
}

fn numero(p: impl AsRef<Path>) -> Option<f64> {
    texto(p)?.parse().ok()
}

fn carpetas(p: impl AsRef<Path>) -> Vec<PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

/// (tiempo ocupado, tiempo total) desde el arranque, de la primera línea de /proc/stat.
fn ocupacion(stat: &str) -> Option<(u64, u64)> {
    let n: Vec<u64> = stat.lines().next()?.split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
    if n.len() < 5 {
        return None;
    }
    let total = n.iter().sum::<u64>();
    Some((total - n[3] - n[4], total)) // parado y esperando al disco
}

/// (total, disponible) en bytes, de /proc/meminfo.
fn memoria(info: &str) -> Option<(f64, f64)> {
    let campo = |nombre: &str| -> Option<f64> {
        let l = info.lines().find(|l| l.starts_with(nombre))?;
        Some(l.split_whitespace().nth(1)?.parse::<f64>().ok()? * 1024.0)
    };
    Some((campo("MemTotal:")?, campo("MemAvailable:")?))
}

/// Sensor de temperatura de uno de esos controladores; se prefiere el que lleva una de esas etiquetas.
fn sensor(controladores: &[&str], etiquetas: &[&str]) -> Option<PathBuf> {
    for nombre in controladores {
        for h in carpetas("/sys/class/hwmon") {
            if texto(h.join("name")).as_deref() != Some(nombre) {
                continue;
            }
            let entradas: Vec<_> = carpetas(&h)
                .into_iter()
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("temp") && n.ends_with("_input")))
                .collect();
            let etiqueta = |p: &PathBuf| texto(p.to_string_lossy().replace("_input", "_label"));
            let elegida = etiquetas.iter().find_map(|e| entradas.iter().find(|p| etiqueta(p).as_deref() == Some(e)));
            if let Some(p) = elegida.or(entradas.first()) {
                return Some(p.clone());
            }
        }
    }
    None
}

fn grados(p: &Option<PathBuf>) -> Option<f64> {
    numero(p.as_ref()?).map(|m| m / 1000.0).filter(|t| (1.0..=125.0).contains(t))
}

/// Disco en el que está `/`, por su número de dispositivo: nvme0n1, sda...
fn disco_del_sistema() -> Option<String> {
    let montajes = texto("/proc/self/mountinfo")?;
    let linea = montajes.lines().find(|l| l.split_whitespace().nth(4) == Some("/"))?;
    let real = |mm: &str| std::fs::canonicalize(format!("/sys/dev/block/{mm}")).ok();
    // En btrfs el número es virtual: se usa el dispositivo que aparece detrás del guion.
    let ruta = real(linea.split_whitespace().nth(2)?).or_else(|| {
        let origen = linea.split(" - ").nth(1)?.split_whitespace().nth(1)?;
        let nombre = std::fs::canonicalize(origen).ok()?.file_name()?.to_owned();
        std::fs::canonicalize(Path::new("/sys/class/block").join(nombre)).ok()
    })?;
    // Cifrado o LVM: se baja hasta el disco de debajo.
    let ruta = carpetas(ruta.join("slaves")).first().and_then(|s| std::fs::canonicalize(s).ok()).unwrap_or(ruta);
    let disco = if ruta.join("partition").exists() { ruta.parent()?.to_owned() } else { ruta };
    Some(disco.file_name()?.to_str()?.to_owned())
}

/// Milisegundos con trabajo pendiente, de /sys/block/X/stat.
fn ocupado_disco(disco: &str) -> Option<f64> {
    texto(format!("/sys/block/{disco}/stat"))?.split_whitespace().nth(9)?.parse().ok()
}

// ---------- Gráfica ----------

/// `nvidia-smi` se queda abierto escribiendo una línea cada segundo: así no se lanza un programa en cada lectura.
struct Nvidia {
    proceso: Child,
    ultima: Arc<Mutex<Option<(Instant, String)>>>,
}

impl Nvidia {
    fn abrir() -> Option<Self> {
        if !Path::new("/proc/driver/nvidia/version").exists() {
            return None;
        }
        let mut proceso = Command::new("nvidia-smi")
            .args(["--query-gpu=temperature.gpu,utilization.gpu,clocks.gr,power.draw,memory.used", "--format=csv,noheader,nounits", "--id=0", "--loop=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let salida = proceso.stdout.take()?;
        let ultima = Arc::new(Mutex::new(None));
        let u = ultima.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(salida).lines().map_while(Result::ok) {
                *u.lock().unwrap() = Some((Instant::now(), l));
            }
        });
        Some(Self { proceso, ultima })
    }

    fn leer(&self, l: &mut Lecturas) {
        if let Some((cuando, t)) = &*self.ultima.lock().unwrap()
            && cuando.elapsed() < Duration::from_secs(5)
        {
            leer_nvidia(t, l);
        }
    }
}

impl Drop for Nvidia {
    fn drop(&mut self) {
        let _ = self.proceso.kill();
        let _ = self.proceso.wait();
    }
}

fn leer_nvidia(linea: &str, l: &mut Lecturas) {
    use Metrica::*;
    // Lo que la gráfica no da viene como «[N/A]» y se salta.
    for (m, v) in [GpuTemp, GpuUso, GpuMhz, GpuVatios, GpuVram].into_iter().zip(linea.split(',')) {
        if let Ok(v) = v.trim().parse::<f64>() {
            l.insert(m, if m == GpuVram { v / 1024.0 } else { v });
        }
    }
}

/// Gráficas AMD (y parte de los datos en Intel), por /sys.
struct Drm {
    dispositivo: PathBuf,
    hwmon: Option<PathBuf>,
}

impl Drm {
    fn abrir() -> Option<Self> {
        let mut mejor: Option<(f64, Self)> = None;
        for c in carpetas("/sys/class/drm") {
            let d = c.join("device");
            if !d.join("gpu_busy_percent").exists() {
                continue;
            }
            // Con dos gráficas, la que tiene más memoria propia es la de jugar.
            let vram = numero(d.join("mem_info_vram_total")).unwrap_or(0.0);
            if mejor.as_ref().is_none_or(|m| vram > m.0) {
                let hwmon = carpetas(d.join("hwmon")).into_iter().next();
                mejor = Some((vram, Self { dispositivo: d, hwmon }));
            }
        }
        mejor.map(|m| m.1)
    }

    fn leer(&self, l: &mut Lecturas) {
        use Metrica::*;
        let h = |n: &str| numero(self.hwmon.as_ref()?.join(n));
        for (m, v) in [
            (GpuTemp, h("temp1_input").map(|v| v / 1e3)),
            (GpuUso, numero(self.dispositivo.join("gpu_busy_percent"))),
            (GpuMhz, h("freq1_input").map(|v| v / 1e6)),
            (GpuVatios, h("power1_average").or_else(|| h("power1_input")).map(|v| v / 1e6)),
            (GpuVram, numero(self.dispositivo.join("mem_info_vram_used")).map(|v| v / GIB)),
        ] {
            if let Some(v) = v {
                l.insert(m, v);
            }
        }
    }
}

// ---------- Bucle ----------

struct Lector {
    cpu: Option<PathBuf>,
    disco_temp: Option<PathBuf>,
    disco: Option<String>,
    drm: Option<Drm>,
    nvidia: Option<Nvidia>,
    antes_cpu: Option<(u64, u64)>,
    antes_disco: Option<(Instant, f64)>,
}

impl Lector {
    fn nuevo() -> Self {
        Self {
            cpu: sensor(&["coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz"], &["Package id 0", "Tctl", "Tdie"]),
            disco_temp: sensor(&["nvme", "drivetemp"], &["Composite"]),
            disco: disco_del_sistema(),
            drm: Drm::abrir(),
            nvidia: None,
            antes_cpu: None,
            antes_disco: None,
        }
    }

    fn leer(&mut self, pedidas: &BTreeSet<Metrica>) -> Lecturas {
        use Metrica::*;
        let mut l = Lecturas::new();
        if let Some(ahora) = texto("/proc/stat").and_then(|t| ocupacion(&t))
            && let Some(antes) = self.antes_cpu.replace(ahora)
            && ahora.1 > antes.1
        {
            l.insert(CpuUso, (ahora.0.saturating_sub(antes.0)) as f64 * 100.0 / (ahora.1 - antes.1) as f64);
        }
        // La del núcleo más rápido: con la media, los que están dormidos esconden el turbo.
        let mhz = carpetas("/sys/devices/system/cpu/cpufreq").iter().filter_map(|p| numero(p.join("scaling_cur_freq"))).fold(0.0, f64::max);
        if mhz > 0.0 {
            l.insert(CpuMhz, mhz / 1000.0);
        }
        if let Some((total, libre)) = texto("/proc/meminfo").and_then(|t| memoria(&t)) {
            l.insert(RamPct, (total - libre) * 100.0 / total);
            l.insert(RamGb, (total - libre) / GIB);
        }
        if let Some(t) = grados(&self.cpu) {
            l.insert(CpuTemp, t);
        }
        if let Some(t) = grados(&self.disco_temp) {
            l.insert(DiscoTemp, t);
        }
        if let Some(ms) = self.disco.as_deref().and_then(ocupado_disco) {
            let ahora = Instant::now();
            if let Some((cuando, antes)) = self.antes_disco.replace((ahora, ms)) {
                let pasado = (ahora - cuando).as_secs_f64() * 1000.0;
                l.insert(DiscoUso, ((ms - antes) * 100.0 / pasado.max(1.0)).clamp(0.0, 100.0));
            }
        }
        // Sin datos de la gráfica en pantalla no se la despierta.
        if [GpuTemp, GpuUso, GpuMhz, GpuVatios, GpuVram].iter().any(|m| pedidas.contains(m)) {
            if self.nvidia.is_none() {
                self.nvidia = Nvidia::abrir();
            }
            match (&self.nvidia, &self.drm) {
                (Some(n), _) => n.leer(&mut l),
                (None, Some(d)) => d.leer(&mut l),
                _ => {}
            }
        } else {
            self.nvidia = None;
        }
        l
    }
}

/// `monitor --leer`: escribe una lectura en el terminal y termina.
pub fn escribir_lecturas() {
    let todas: BTreeSet<Metrica> = GRUPOS.iter().flat_map(|g| g.metricas).copied().collect();
    let mut lector = Lector::nuevo();
    lector.leer(&todas);
    std::thread::sleep(Duration::from_millis(1200));
    let l = lector.leer(&todas);
    for g in GRUPOS {
        for &m in g.metricas.iter().filter(|m| !m.es_fps()) {
            println!("{} · {}: {}", g.nombre, m.nombre(), m.formatear(l.get(&m).copied()));
        }
    }
}

pub fn bucle(c: &Compartido) {
    let contador = match Contador::iniciar() {
        Ok(k) => Some(k),
        Err(e) => {
            *c.aviso_fps.lock().unwrap() = Some(e);
            None
        }
    };
    let mut lector = Lector::nuevo();
    let mut fecha = Config::fecha();
    while !c.saliendo() {
        let inicio = Instant::now();
        let (elegidas, intervalo) = {
            let g = c.config.lock().unwrap();
            (g.metricas.clone(), Duration::from_millis(g.intervalo_ms))
        };
        let mut l = lector.leer(&elegidas);
        if let Some(m) = contador.as_ref().and_then(Contador::medir) {
            l.insert(Metrica::Fps, m.fps);
            l.insert(Metrica::Fotograma, m.ms);
            if let Some(u) = m.uno_bajo {
                l.insert(Metrica::UnoBajo, u);
            }
        }
        *c.lecturas.lock().unwrap() = l;
        c.avisar();
        while inicio.elapsed() < intervalo && !c.saliendo() {
            std::thread::sleep(Duration::from_millis(50));
            // El archivo de ajustes también se puede cambiar a mano.
            let actual = Config::fecha();
            if actual != fecha {
                fecha = actual;
                if let Some(nueva) = Config::leer() {
                    *c.config.lock().unwrap() = nueva;
                    c.avisar();
                }
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn uso_de_cpu_y_memoria() {
        assert_eq!(ocupacion("cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 1"), Some((150, 1000)));
        assert_eq!(memoria("MemTotal: 1000 kB\nMemFree: 1 kB\nMemAvailable: 250 kB"), Some((1_024_000.0, 256_000.0)));
    }

    #[test]
    fn linea_de_nvidia() {
        let mut l = Lecturas::new();
        leer_nvidia("61, 97, 2370, [N/A], 5120", &mut l);
        assert_eq!(l.get(&Metrica::GpuTemp), Some(&61.0));
        assert_eq!(l.get(&Metrica::GpuVatios), None);
        assert_eq!(l.get(&Metrica::GpuVram), Some(&5.0));
    }
}
