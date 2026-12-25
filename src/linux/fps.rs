//! FPS de la ventana activa con la extensión Present de X11: el servidor avisa cada vez que esa ventana enseña un
//! fotograma. No se inyecta nada en el juego ni hacen falta permisos. Los juegos de Steam y Proton pasan por aquí
//! también en Wayland (XWayland); los programas nativos de Wayland no se pueden medir así.

use crate::medida::{HISTORIAL, Medida, medir};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::present::{self, CompleteKind, ConnectionExt as _, EventMask};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

#[derive(Default)]
struct Estado {
    ventana: Window,
    tiempos: VecDeque<i64>,
    /// Cuándo ha llegado el último: su reloj es el de X11, no el nuestro.
    llegada: Option<Instant>,
}

pub struct Contador {
    estado: Arc<Mutex<Estado>>,
}

/// Ventana con el foco, según el gestor de ventanas; 0 si no hay.
pub fn ventana_activa(c: &RustConnection, raiz: Window, atomo: u32) -> Window {
    c.get_property(false, raiz, atomo, AtomEnum::WINDOW, 0, 1)
        .ok()
        .and_then(|r| r.reply().ok())
        .and_then(|r| r.value32()?.next())
        .unwrap_or(0)
}

/// La ventana y sus descendientes: muchos juegos dibujan en una ventana interior.
fn con_hijas(c: &RustConnection, v: Window) -> Vec<Window> {
    let mut todas = vec![v];
    let mut i = 0;
    while i < todas.len() && todas.len() < 32 {
        if let Some(r) = c.query_tree(todas[i]).ok().and_then(|r| r.reply().ok()) {
            todas.extend(r.children);
        }
        i += 1;
    }
    todas
}

impl Contador {
    pub fn iniciar() -> Result<Self, String> {
        let fallo = |e: &dyn std::fmt::Display| format!("No se pueden medir los FPS: {e}");
        let (c, pantalla) = x11rb::connect(None).map_err(|e| fallo(&e))?;
        if c.extension_information(present::X11_EXTENSION_NAME).map_err(|e| fallo(&e))?.is_none() {
            return Err("El servidor gráfico no tiene la extensión Present: no hay FPS.".into());
        }
        c.present_query_version(1, 2).map_err(|e| fallo(&e))?.reply().map_err(|e| fallo(&e))?;
        let raiz = c.setup().roots[pantalla].root;
        let atomo = c.intern_atom(false, b"_NET_ACTIVE_WINDOW").map_err(|e| fallo(&e))?.reply().map_err(|e| fallo(&e))?.atom;

        let estado = Arc::new(Mutex::new(Estado::default()));
        let inicio = Instant::now();
        let compartido = estado.clone();
        std::thread::Builder::new()
            .name("fps".into())
            .spawn(move || {
                let mut suscritas: Vec<(u32, Window)> = Vec::new();
                let mut revisado: Option<Instant> = None;
                loop {
                    // Dos veces por segundo se mira qué ventana está delante.
                    if revisado.is_none_or(|r| r.elapsed().as_millis() >= 500) {
                        revisado = Some(Instant::now());
                        let activa = ventana_activa(&c, raiz, atomo);
                        let mut e = compartido.lock().unwrap();
                        if activa != 0 && activa != e.ventana {
                            e.ventana = activa;
                            e.tiempos.clear();
                            for (id, v) in suscritas.drain(..) {
                                // Puede que la ventana ya no exista: el error no importa.
                                if let Ok(r) = c.present_select_input(id, v, EventMask::NO_EVENT) {
                                    r.ignore_error();
                                }
                            }
                        }
                        drop(e);
                        // La ventana interior del juego puede aparecer más tarde que la de fuera.
                        if activa != 0 {
                            for v in con_hijas(&c, activa) {
                                if suscritas.iter().any(|s| s.1 == v) {
                                    continue;
                                }
                                let Ok(id) = c.generate_id() else { return };
                                if let Ok(r) = c.present_select_input(id, v, EventMask::COMPLETE_NOTIFY) {
                                    r.ignore_error();
                                    suscritas.push((id, v));
                                }
                            }
                        }
                        if c.flush().is_err() {
                            return;
                        }
                    }
                    loop {
                        match c.poll_for_event() {
                            Ok(Some(Event::PresentCompleteNotify(e))) if e.kind == CompleteKind::PIXMAP => {
                                let t = (inicio.elapsed().as_nanos() / 100) as i64;
                                let mut s = compartido.lock().unwrap();
                                // `ust` es la hora del fotograma en microsegundos; si no viene, vale la de llegada.
                                s.llegada = Some(Instant::now());
                                s.tiempos.push_back(if e.ust != 0 { e.ust as i64 * 10 } else { t });
                                while s.tiempos.len() > 5000 {
                                    s.tiempos.pop_front();
                                }
                            }
                            Ok(Some(_)) => {}
                            Ok(None) => break,
                            Err(_) => return,
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            })
            .map_err(|e| fallo(&e))?;
        Ok(Self { estado })
    }

    pub fn medir(&self) -> Option<Medida> {
        let mut e = self.estado.lock().unwrap();
        if e.llegada.is_none_or(|l| l.elapsed().as_millis() > 1500) {
            return None;
        }
        let ultimo = *e.tiempos.back()?;
        while e.tiempos.front().is_some_and(|t| ultimo - t > HISTORIAL) {
            e.tiempos.pop_front();
        }
        medir(&e.tiempos, ultimo)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::Duration;
    use x11rb::protocol::xproto::{CreateWindowAux, PropMode, WindowClass};
    use x11rb::wrapper::ConnectionExt as _;

    /// Presenta fotogramas a un ritmo conocido en una ventana interior. Necesita una pantalla X11 sin gestor de
    /// ventanas: `xvfb-run cargo test -- --ignored`
    #[test]
    #[ignore]
    fn cuenta_los_fotogramas_de_la_ventana_activa() {
        let (c, n) = x11rb::connect(None).unwrap();
        let s = c.setup().roots[n].clone();
        let ventana = |madre| {
            let v = c.generate_id().unwrap();
            c.create_window(s.root_depth, v, madre, 0, 0, 200, 200, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new()).unwrap();
            c.map_window(v).unwrap();
            v
        };
        let fuera = ventana(s.root);
        let dentro = ventana(fuera);
        let atomo = c.intern_atom(false, b"_NET_ACTIVE_WINDOW").unwrap().reply().unwrap().atom;
        c.change_property32(PropMode::REPLACE, s.root, atomo, AtomEnum::WINDOW, &[fuera]).unwrap();
        let mapa = c.generate_id().unwrap();
        c.create_pixmap(s.root_depth, mapa, dentro, 200, 200).unwrap();
        c.flush().unwrap();

        let k = Contador::iniciar().unwrap();
        std::thread::sleep(Duration::from_millis(700));
        let inicio = Instant::now();
        for i in 0..100u32 {
            // Opción 1 (async): sin esperar al refresco de la pantalla.
            c.present_pixmap(dentro, mapa, i, x11rb::NONE, x11rb::NONE, 0, 0, x11rb::NONE, x11rb::NONE, x11rb::NONE, 1, 0, 0, 0, &[]).unwrap();
            c.flush().unwrap();
            std::thread::sleep((inicio + Duration::from_millis(25) * (i + 1)).saturating_duration_since(Instant::now()));
        }
        let m = k.medir().expect("no ha llegado ningún fotograma");
        println!("{m:?}");
        assert!((m.fps - 40.0).abs() < 3.0, "{m:?}");
        std::thread::sleep(Duration::from_millis(1700));
        assert_eq!(k.medir(), None);
    }
}
