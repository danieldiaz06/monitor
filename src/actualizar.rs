//! Actualización automática: baja la versión nueva de las Releases de GitHub, comprueba su SHA-256 y sustituye el
//! ejecutable. La copia abierta sigue igual; la nueva se usa la próxima vez que se abra Monitor.
//!
//! Sin librerías de red: en Windows descarga el propio sistema (urlmon) y en Linux, `curl`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const ORIGEN: &str = "https://github.com/danieldiaz06/monitor/releases/latest/download";
#[cfg(windows)]
const PLATAFORMA: &str = "windows";
#[cfg(not(windows))]
const PLATAFORMA: &str = "linux";

static LISTA: AtomicBool = AtomicBool::new(false);

/// Ya está puesta la versión nueva, a falta de volver a abrir.
pub fn lista() -> bool {
    LISTA.load(Ordering::Relaxed)
}

/// Número de la compilación de GitHub Actions; 0 si se ha compilado en local (no se actualiza).
fn propia() -> u64 {
    option_env!("COMPILACION").and_then(|n| n.parse().ok()).unwrap_or(0)
}

pub fn iniciar() {
    if propia() == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("actualizar".into()).spawn(|| {
        if let Some(exe) = ejecutable() {
            let _ = std::fs::remove_file(exe.with_extension("viejo"));
        }
        std::thread::sleep(Duration::from_secs(20));
        while !lista() {
            if comprobar() == Some(true) {
                LISTA.store(true, Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

/// En un AppImage, el archivo que hay que cambiar es el propio AppImage, no lo que lleva dentro.
fn ejecutable() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok())
}

/// (compilación, nombre, SHA-256) del archivo de esta plataforma.
fn leer_ficha(texto: &str, plataforma: &str) -> Option<(u64, String, String)> {
    // La escribe nuestro propio flujo de GitHub, siempre con la misma forma: no hace falta un lector de JSON completo.
    let junto: String = texto.chars().filter(|c| !c.is_whitespace()).collect();
    let tras = |t: &str, clave: &str| t.split_once(clave).map(|(_, r)| r.to_owned());
    let numero = tras(&junto, "\"compilacion\":")?;
    let compilacion = numero.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    let bloque = tras(&junto, &format!("\"{plataforma}\":{{"))?;
    let bloque = bloque.split('}').next()?;
    let campo = |clave: &str| Some(tras(bloque, &format!("\"{clave}\":\""))?.split('"').next()?.to_owned());
    let (nombre, suma) = (campo("nombre")?, campo("sha256")?);
    let nombre_valido = !nombre.is_empty() && nombre.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    let suma_valida = suma.len() == 64 && suma.chars().all(|c| c.is_ascii_hexdigit());
    (nombre_valido && suma_valida).then_some((compilacion, nombre, suma))
}

/// `Some(true)` si se ha puesto una versión nueva; `None` si algo falla (sin red, sin permiso para escribir...).
fn comprobar() -> Option<bool> {
    let exe = ejecutable()?;
    let (nuevo, viejo) = (exe.with_extension("nuevo"), exe.with_extension("viejo"));
    bajar(&format!("{ORIGEN}/actualizacion.json"), &nuevo)?;
    let ficha = std::fs::read_to_string(&nuevo).ok();
    let _ = std::fs::remove_file(&nuevo);
    let (compilacion, nombre, suma) = leer_ficha(&ficha?, PLATAFORMA)?;
    if compilacion <= propia() {
        return Some(false);
    }
    bajar(&format!("{ORIGEN}/{nombre}"), &nuevo)?;
    if !sha256(&nuevo).is_some_and(|s| s.eq_ignore_ascii_case(&suma)) {
        let _ = std::fs::remove_file(&nuevo);
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&nuevo, std::fs::Permissions::from_mode(0o755)).ok()?;
    }
    // Un ejecutable en marcha no se puede sobrescribir, pero sí cambiar de nombre.
    std::fs::rename(&exe, &viejo).ok()?;
    if std::fs::rename(&nuevo, &exe).is_err() {
        let _ = std::fs::rename(&viejo, &exe);
        return None;
    }
    #[cfg(unix)]
    let _ = std::fs::remove_file(&viejo);
    Some(true)
}

#[cfg(not(windows))]
fn bajar(url: &str, destino: &Path) -> Option<()> {
    let r = std::process::Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--max-time", "600", "-o"])
        .arg(destino)
        .arg(url)
        .status()
        .ok()?;
    r.success().then_some(())
}

#[cfg(not(windows))]
fn sha256(archivo: &Path) -> Option<String> {
    let r = std::process::Command::new("sha256sum").arg(archivo).output().ok()?;
    let t = String::from_utf8(r.stdout).ok()?;
    // Con nombres raros, sha256sum antepone una barra invertida.
    Some(t.split_whitespace().next()?.trim_start_matches('\\').to_owned())
}

#[cfg(windows)]
fn bajar(url: &str, destino: &Path) -> Option<()> {
    use windows::Win32::System::Com::Urlmon::URLDownloadToFileW;
    use windows::core::HSTRING;
    // El número final evita la copia guardada en la caché del sistema; GitHub lo ignora.
    let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    unsafe { URLDownloadToFileW(None, &HSTRING::from(format!("{url}?t={ahora}")), &HSTRING::from(destino), 0, None) }.ok()
}

#[cfg(windows)]
fn sha256(archivo: &Path) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let datos = std::fs::read(archivo).ok()?;
    let mut r = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &datos, &mut r) }.ok().ok()?;
    Some(r.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_la_ficha_de_su_plataforma() {
        let s = "ab".repeat(32);
        let t = format!(
            "{{\"compilacion\": 12, \"archivos\": {{\"windows\": {{\"nombre\":\"monitor.exe\",\"sha256\":\"{s}\"}},\n\"linux\":{{\"nombre\":\"Monitor-x86_64\",\"sha256\":\"{s}\"}}}}}}"
        );
        assert_eq!(leer_ficha(&t, "linux"), Some((12, "Monitor-x86_64".into(), s.clone())));
        assert_eq!(leer_ficha(&t, "windows"), Some((12, "monitor.exe".into(), s)));
        assert_eq!(leer_ficha(&t, "android"), None);
        assert_eq!(leer_ficha(&t.replace("monitor.exe", "../otro.exe"), "windows"), None);
    }

    #[test]
    fn calcula_el_sha256() {
        let f = std::env::temp_dir().join(format!("monitor-sha-{}", std::process::id()));
        std::fs::write(&f, "abc").unwrap();
        let s = sha256(&f).unwrap();
        std::fs::remove_file(&f).unwrap();
        assert_eq!(s.to_lowercase(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
