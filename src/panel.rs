//! Panel superpuesto: una ventana transparente que no recibe el ratón ni el foco.

use crate::compartir::{Integracion, integracion};
use crate::datos::{Compartido, Config, Esquina, GRUPOS, Lecturas};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

/// Caracteres que ocupa cada dato, para que las columnas no bailen al cambiar las cifras.
const ANCHO_ETIQUETA: usize = 4;
const ANCHO_DATO: usize = 9;

struct Trozo {
    fila: usize,
    columna: usize,
    texto: String,
    color: u32,
}

/// Coloca los datos elegidos: una fila por componente, con cada dato alineado a la derecha.
fn componer(config: &Config, l: &Lecturas) -> Vec<Trozo> {
    let mut trozos = Vec::new();
    let mut fila = 0;
    for g in GRUPOS {
        let elegidas: Vec<_> = g.metricas.iter().filter(|m| config.metricas.contains(m)).collect();
        if elegidas.is_empty() {
            continue;
        }
        trozos.push(Trozo { fila, columna: 0, texto: g.etiqueta.into(), color: g.color });
        for (i, &&m) in elegidas.iter().enumerate() {
            let valor = l.get(&m).copied();
            let color = match valor {
                None => 0x9AA0A6,
                Some(v) if m.es_temperatura() && v >= 90.0 => 0xFF6B6B,
                Some(v) if m.es_temperatura() && v >= 80.0 => 0xFFC857,
                _ => 0xFFFFFF,
            };
            let texto = m.formatear(valor);
            let fin = ANCHO_ETIQUETA + (i + 1) * ANCHO_DATO;
            trozos.push(Trozo { fila, columna: fin.saturating_sub(texto.chars().count()), texto, color });
        }
        fila += 1;
    }
    trozos
}

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let c = |d: u32| ((rgb >> d) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a }
}

struct Panel {
    hwnd: HWND,
    dc: HDC,
    lienzo: ID2D1DCRenderTarget,
    letras: IDWriteFactory,
    datos: Arc<Compartido>,
    version: u64,
    monitor: HMONITOR,
    integrado: bool,
}

impl Panel {
    fn nuevo(hwnd: HWND, datos: Arc<Compartido>) -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let lienzo = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            lienzo.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let letras = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let dc = CreateCompatibleDC(None);
            Ok(Self { hwnd, dc, lienzo, letras, datos, version: 0, monitor: HMONITOR::default(), integrado: false })
        }
    }

    fn actualizar(&mut self) {
        unsafe {
            let delante = GetForegroundWindow();
            let monitor = MonitorFromWindow(delante, MONITOR_DEFAULTTOPRIMARY);
            let version = self.datos.version.load(Ordering::Acquire);
            let integrado = integracion(delante) != Integracion::Ninguna;
            if version == self.version && monitor == self.monitor && integrado == self.integrado {
                return;
            }
            self.version = version;
            self.monitor = monitor;
            self.integrado = integrado;
            let config = self.datos.config.lock().unwrap().clone();
            let trozos = componer(&config, &self.datos.lecturas.lock().unwrap());
            if !config.visible || integrado || trozos.is_empty() || self.pintar(&config, &trozos).is_err() {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                return;
            }
            // Los juegos sin bordes también se ponen encima: se recupera el sitio en cada lectura.
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn pintar(&self, config: &Config, trozos: &[Trozo]) -> Result<()> {
        unsafe {
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(self.monitor, &mut info).ok()?;
            let (mut ppp, mut y) = (96, 96);
            let _ = GetDpiForMonitor(self.monitor, MDT_EFFECTIVE_DPI, &mut ppp, &mut y);
            let escala = ppp as f32 / 96.0;
            let letra = config.tamano * escala;

            let formato = self.letras.CreateTextFormat(
                w!("Consolas"),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                letra,
                w!("es-ES"),
            )?;
            formato.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let muestra: Vec<u16> = "0".encode_utf16().collect();
            let mut medidas = DWRITE_TEXT_METRICS::default();
            self.letras.CreateTextLayout(&muestra, &formato, 1000.0, 1000.0)?.GetMetrics(&mut medidas)?;
            let (paso, alto_fila) = (medidas.width, (medidas.height * 1.12).ceil());

            let margen = (letra * 0.55).round();
            let columnas = trozos.iter().map(|t| t.columna + t.texto.chars().count()).max().unwrap_or(0);
            let filas = trozos.iter().map(|t| t.fila + 1).max().unwrap_or(0);
            let ancho = (columnas as f32 * paso + margen * 2.0).ceil() as i32;
            let alto = (filas as f32 * alto_fila + margen * 1.4).ceil() as i32;

            let cabecera = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: ancho,
                    biHeight: -alto,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let mapa = CreateDIBSection(Some(self.dc), &cabecera, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let anterior = SelectObject(self.dc, mapa.into());
            let resultado = (|| {
                self.lienzo.BindDC(self.dc, &RECT { left: 0, top: 0, right: ancho, bottom: alto })?;
                self.lienzo.BeginDraw();
                self.lienzo.Clear(Some(&color(0, 0.0)));
                let fondo = self.lienzo.CreateSolidColorBrush(&color(0x101214, config.fondo / 100.0), None)?;
                let radio = 6.0 * escala;
                let hoja = D2D_RECT_F { left: 0.0, top: 0.0, right: ancho as f32, bottom: alto as f32 };
                self.lienzo.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: hoja, radiusX: radio, radiusY: radio }, &fondo);
                let sombra = self.lienzo.CreateSolidColorBrush(&color(0, 0.8), None)?;
                for t in trozos {
                    let texto: Vec<u16> = t.texto.encode_utf16().collect();
                    let x = margen + t.columna as f32 * paso;
                    let y = margen * 0.7 + t.fila as f32 * alto_fila;
                    let tinta = self.lienzo.CreateSolidColorBrush(&color(t.color, 1.0), None)?;
                    // Con sombra se lee aunque el fondo esté al 0 %.
                    for (d, pincel) in [(escala.max(1.0), &sombra), (0.0, &tinta)] {
                        let caja = D2D_RECT_F { left: x + d, top: y + d, right: hoja.right + 100.0, bottom: hoja.bottom + 100.0 };
                        self.lienzo.DrawText(
                            &texto,
                            &formato,
                            &caja,
                            pincel,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
                self.lienzo.EndDraw(None, None)?;

                let m = info.rcMonitor;
                let borde = (12.0 * escala) as i32;
                let (izq, der) = (m.left + borde, m.right - ancho - borde);
                let (arr, aba) = (m.top + borde, m.bottom - alto - borde);
                let (x, y) = match config.esquina {
                    Esquina::ArribaIzquierda => (izq, arr),
                    Esquina::ArribaDerecha => (der, arr),
                    Esquina::AbajoIzquierda => (izq, aba),
                    Esquina::AbajoDerecha => (der, aba),
                };
                UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    Some(&POINT { x, y }),
                    Some(&SIZE { cx: ancho, cy: alto }),
                    Some(self.dc),
                    Some(&POINT::default()),
                    COLORREF(0),
                    Some(&BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                        ..Default::default()
                    }),
                    ULW_ALPHA,
                )
            })();
            SelectObject(self.dc, anterior);
            let _ = DeleteObject(mapa.into());
            resultado
        }
    }
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

unsafe extern "system" fn procedimiento(h: HWND, mensaje: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match mensaje {
        WM_TIMER | WM_HOTKEY => {
            PANEL.with(|p| {
                // Windows puede reentrar aquí mientras se pinta; en ese caso se deja para el siguiente.
                let Ok(mut p) = p.try_borrow_mut() else { return };
                let Some(p) = p.as_mut() else { return };
                if p.datos.saliendo() {
                    unsafe { PostQuitMessage(0) };
                    return;
                }
                if mensaje == WM_HOTKEY {
                    let mut c = p.datos.config.lock().unwrap();
                    c.visible = !c.visible;
                    let _ = c.guardar();
                    drop(c);
                    p.datos.avisar();
                }
                p.actualizar();
            });
            LRESULT(0)
        }
        // El panel solo se quita al cerrar los ajustes.
        WM_CLOSE => LRESULT(0),
        // Sin ventana no hay temporizador: hay que salir del bucle o la app no terminaría nunca.
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, mensaje, wp, lp) },
    }
}

pub fn ejecutar(datos: Arc<Compartido>) -> Result<()> {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let modulo = GetModuleHandleW(None)?;
        let clase = w!("MonitorPanel");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedimiento),
            hInstance: modulo.into(),
            lpszClassName: clase,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            clase,
            w!("Panel de Monitor"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(modulo.into()),
            None,
        )?;
        let panel = Panel::nuevo(hwnd, datos)?;
        PANEL.with(|p| *p.borrow_mut() = Some(panel));
        let _ = RegisterHotKey(Some(hwnd), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'O' as u32);
        SetTimer(Some(hwnd), 1, 100, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        PANEL.with(|p| p.borrow_mut().take());
        let _ = DestroyWindow(hwnd);
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::datos::Metrica;

    #[test]
    fn solo_salen_los_datos_elegidos_y_alineados() {
        let c = Config { metricas: [Metrica::GpuTemp, Metrica::RamPct].into(), ..Default::default() };
        let t = componer(&c, &[(Metrica::GpuTemp, 95.0), (Metrica::CpuUso, 10.0)].into());
        let textos: Vec<_> = t.iter().map(|t| (t.fila, t.texto.as_str())).collect();
        assert_eq!(textos, [(0, "GPU"), (0, "95 °C"), (1, "RAM"), (1, "--")]);
        assert_eq!(t[1].columna + 5, t[3].columna + 2);
        assert_eq!(t[1].color, 0xFF6B6B);
    }
}
