//! Panel superpuesto en Linux: una ventana de X11 transparente que no recibe el ratón ni el foco.
//! En Wayland funciona por XWayland, así que se ve sobre los juegos de Steam y Proton.

use crate::composicion::{Trozo, componer};
use crate::datos::{Compartido, Config, Esquina};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::connection::Connection;
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::Event;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const SELECCION: &[u8] = b"_MONITOR_RENDIMIENTO";

/// La copia abierta es la dueña de una selección de X11 con nuestro nombre.
pub fn ya_abierto() -> bool {
    let buscar = || -> Option<bool> {
        let (c, _) = x11rb::connect(None).ok()?;
        let a = c.intern_atom(false, SELECCION).ok()?.reply().ok()?.atom;
        Some(c.get_selection_owner(a).ok()?.reply().ok()?.owner != x11rb::NONE)
    };
    buscar().unwrap_or(false)
}

/// Imagen BGRA con el alfa ya multiplicado, como la quiere X11.
struct Lienzo {
    ancho: usize,
    alto: usize,
    px: Vec<u8>,
}

impl Lienzo {
    fn mezclar(&mut self, x: i32, y: i32, rgb: u32, a: f32) {
        if x < 0 || y < 0 || x as usize >= self.ancho || y as usize >= self.alto || a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let i = (y as usize * self.ancho + x as usize) * 4;
        for (k, c) in [rgb & 0xFF, rgb >> 8 & 0xFF, rgb >> 16 & 0xFF, 255].into_iter().enumerate() {
            self.px[i + k] = (c as f32 * a + self.px[i + k] as f32 * (1.0 - a)).round() as u8;
        }
    }

    fn fondo(&mut self, radio: f32, rgb: u32, a: f32) {
        let (w, h) = (self.ancho as f32, self.alto as f32);
        for y in 0..self.alto {
            for x in 0..self.ancho {
                // Distancia al borde redondeado, para suavizar las esquinas.
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let dx = (radio - px).max(px - (w - radio)).max(0.0);
                let dy = (radio - py).max(py - (h - radio)).max(0.0);
                let dentro = (radio - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                self.mezclar(x as i32, y as i32, rgb, a * dentro);
            }
        }
    }

    fn texto(&mut self, f: &FontRef, escala: PxScale, (x, base): (f32, f32), t: &str, rgb: u32, a: f32) {
        let paso = f.as_scaled(escala).h_advance(f.glyph_id('0'));
        for (i, c) in t.chars().enumerate() {
            let g = f.glyph_id(c).with_scale_and_position(escala, ab_glyph::point(x + i as f32 * paso, base));
            if let Some(o) = f.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, v| self.mezclar(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, rgb, v * a));
            }
        }
    }
}

fn pintar(config: &Config, trozos: &[Trozo], f: &FontRef) -> Lienzo {
    let escala = PxScale::from(config.tamano * 1.16);
    let s = f.as_scaled(escala);
    let (paso, alto_fila) = (s.h_advance(f.glyph_id('0')), (s.height() * 1.12).ceil());
    let margen = (config.tamano * 0.55).round();
    let columnas = trozos.iter().map(|t| t.columna + t.texto.chars().count()).max().unwrap_or(0);
    let filas = trozos.iter().map(|t| t.fila + 1).max().unwrap_or(0);
    let ancho = (columnas as f32 * paso + margen * 2.0).ceil() as usize;
    let alto = (filas as f32 * alto_fila + margen * 1.4).ceil() as usize;
    let mut l = Lienzo { ancho, alto, px: vec![0; ancho * alto * 4] };
    l.fondo(6.0, 0x101214, config.fondo / 100.0);
    for t in trozos {
        let x = margen + t.columna as f32 * paso;
        let base = margen * 0.7 + t.fila as f32 * alto_fila + s.ascent();
        // Con sombra se lee aunque el fondo esté al 0 %.
        l.texto(f, escala, (x + 1.0, base + 1.0), &t.texto, 0, 0.8);
        l.texto(f, escala, (x, base), &t.texto, t.color, 1.0);
    }
    l
}

struct Panel {
    c: RustConnection,
    pantalla: usize,
    ventana: Window,
    gc: Gcontext,
    activa: Atom,
    visible: bool,
}

impl Panel {
    fn nuevo() -> Result<Self, ReplyOrIdError> {
        let (c, pantalla) = x11rb::connect(None).map_err(|_| ReplyOrIdError::ConnectionError(x11rb::errors::ConnectionError::UnknownError))?;
        let s = &c.setup().roots[pantalla];
        let raiz = s.root;
        // Visual de 32 bits, con transparencia. Sin él (muy raro) el fondo sale opaco.
        let argb = s.allowed_depths.iter().find(|d| d.depth == 32).and_then(|d| d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR));
        let (profundidad, visual) = argb.map_or((COPY_DEPTH_FROM_PARENT, s.root_visual), |v| (32, v.visual_id));
        let mapa = c.generate_id()?;
        c.create_colormap(ColormapAlloc::NONE, mapa, raiz, visual)?.check()?;
        let ventana = c.generate_id()?;
        let opciones = CreateWindowAux::new().override_redirect(1).background_pixel(0).border_pixel(0).colormap(mapa).event_mask(EventMask::EXPOSURE);
        c.create_window(profundidad, ventana, raiz, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &opciones)?.check()?;
        c.change_property8(PropMode::REPLACE, ventana, AtomEnum::WM_NAME, AtomEnum::STRING, b"Panel de Monitor")?;
        // Sin zona de entrada: los clics pasan al juego.
        c.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, ventana, 0, 0, &[])?.check()?;
        let gc = c.generate_id()?;
        c.create_gc(gc, ventana, &CreateGCAux::new())?.check()?;
        let atomo = |n: &[u8]| -> Result<Atom, ReplyOrIdError> { Ok(c.intern_atom(false, n)?.reply()?.atom) };
        c.set_selection_owner(ventana, atomo(SELECCION)?, x11rb::CURRENT_TIME)?;
        let activa = atomo(b"_NET_ACTIVE_WINDOW")?;
        c.flush()?;
        Ok(Self { c, pantalla, ventana, gc, activa, visible: false })
    }

    /// Ctrl+Alt+O enseña y esconde el panel, también con Bloq Mayús o Bloq Núm activados.
    fn atajo(&self) -> Result<Vec<Keycode>, ReplyOrIdError> {
        let s = self.c.setup();
        let n = s.max_keycode - s.min_keycode + 1;
        let m = self.c.get_keyboard_mapping(s.min_keycode, n)?.reply()?;
        let teclas: Vec<Keycode> = (0..n).filter(|&i| m.keysyms.chunks(m.keysyms_per_keycode as usize).nth(i as usize).is_some_and(|k| k.contains(&0x6F))).map(|i| i + s.min_keycode).collect();
        for &t in &teclas {
            for extra in [ModMask::default(), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
                self.c.grab_key(true, s.roots[self.pantalla].root, ModMask::CONTROL | ModMask::M1 | extra, t, GrabMode::ASYNC, GrabMode::ASYNC)?.ignore_error();
            }
        }
        self.c.flush()?;
        Ok(teclas)
    }

    /// Monitor en el que está la ventana activa; si no se sabe, toda la pantalla.
    fn monitor(&self) -> Rectangle {
        let s = &self.c.setup().roots[self.pantalla];
        let todo = Rectangle { x: 0, y: 0, width: s.width_in_pixels, height: s.height_in_pixels };
        let buscar = || -> Option<Rectangle> {
            let ms = self.c.randr_get_monitors(s.root, true).ok()?.reply().ok()?.monitors;
            let v = crate::fps::ventana_activa(&self.c, s.root, self.activa);
            let centro = (v != 0)
                .then(|| {
                    let g = self.c.get_geometry(v).ok()?.reply().ok()?;
                    let p = self.c.translate_coordinates(v, s.root, (g.width / 2) as i16, (g.height / 2) as i16).ok()?.reply().ok()?;
                    Some((p.dst_x as i32, p.dst_y as i32))
                })
                .flatten();
            let dentro = |m: &&x11rb::protocol::randr::MonitorInfo| {
                centro.is_some_and(|(x, y)| (m.x as i32..m.x as i32 + m.width as i32).contains(&x) && (m.y as i32..m.y as i32 + m.height as i32).contains(&y))
            };
            let m = ms.iter().find(dentro).or_else(|| ms.iter().find(|m| m.primary)).or(ms.first())?;
            Some(Rectangle { x: m.x, y: m.y, width: m.width, height: m.height })
        };
        buscar().unwrap_or(todo)
    }

    fn mostrar(&mut self, config: &Config, l: &Lienzo) -> Result<(), ReplyOrIdError> {
        let m = self.monitor();
        const BORDE: i32 = 12;
        let (izq, der) = (m.x as i32 + BORDE, m.x as i32 + m.width as i32 - l.ancho as i32 - BORDE);
        let (arr, aba) = (m.y as i32 + BORDE, m.y as i32 + m.height as i32 - l.alto as i32 - BORDE);
        let (x, y) = match config.esquina {
            Esquina::ArribaIzquierda => (izq, arr),
            Esquina::ArribaDerecha => (der, arr),
            Esquina::AbajoIzquierda => (izq, aba),
            Esquina::AbajoDerecha => (der, aba),
        };
        // Se vuelve a poner encima en cada lectura, por si el juego se ha puesto delante.
        let sitio = ConfigureWindowAux::new().x(x).y(y).width(l.ancho as u32).height(l.alto as u32).stack_mode(StackMode::ABOVE);
        self.c.configure_window(self.ventana, &sitio)?;
        if !self.visible {
            self.c.map_window(self.ventana)?;
            self.visible = true;
        }
        let profundidad = self.c.get_geometry(self.ventana)?.reply()?.depth;
        self.c.put_image(ImageFormat::Z_PIXMAP, self.ventana, self.gc, l.ancho as u16, l.alto as u16, 0, 0, 0, profundidad, &l.px)?;
        self.c.flush()?;
        Ok(())
    }

    fn ocultar(&mut self) -> Result<(), ReplyOrIdError> {
        if std::mem::take(&mut self.visible) {
            self.c.unmap_window(self.ventana)?;
            self.c.flush()?;
        }
        Ok(())
    }
}

pub fn ejecutar(datos: Arc<Compartido>) -> Result<(), ReplyOrIdError> {
    let fuente = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).expect("la fuente va incluida");
    let mut p = Panel::nuevo()?;
    let teclas = p.atajo().unwrap_or_default();
    let mut version = 0;
    while !datos.saliendo() {
        let mut repintar = false;
        while let Some(e) = p.c.poll_for_event()? {
            match e {
                Event::KeyPress(k) if teclas.contains(&k.detail) => {
                    let mut c = datos.config.lock().unwrap();
                    c.visible = !c.visible;
                    let _ = c.guardar();
                    repintar = true;
                }
                Event::Expose(_) => repintar = true,
                _ => {}
            }
        }
        let v = datos.version.load(Ordering::Acquire);
        if v != version || repintar {
            version = v;
            let config = datos.config.lock().unwrap().clone();
            let trozos = componer(&config, &datos.lecturas.lock().unwrap());
            if config.visible && !trozos.is_empty() {
                p.mostrar(&config, &pintar(&config, &trozos, &fuente))?;
            } else {
                p.ocultar()?;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
