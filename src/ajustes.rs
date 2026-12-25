//! Ventana de ajustes: valores en directo y qué se muestra en el panel.

use crate::datos::{Compartido, Esquina, GRUPOS};
use eframe::egui::{self, Align, Color32, Layout, RichText};
#[cfg(windows)]
use eframe::egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;
use std::time::Duration;

const TENUE: Color32 = Color32::from_rgb(150, 156, 164);
const ANCHO_NOMBRE: f32 = 130.0;

pub struct Ajustes {
    datos: Arc<Compartido>,
    error: Option<String>,
    por_guardar: bool,
    por_minimizar: bool,
}

impl Ajustes {
    pub fn nuevo(cc: &eframe::CreationContext, datos: Arc<Compartido>, de_fondo: bool) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.set_theme(egui::Theme::Dark);
        #[cfg(windows)]
        if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            let mut f = FontDefinitions::default();
            f.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(b)));
            f.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
            ctx.set_fonts(f);
        }
        ctx.all_styles_mut(|s| {
            for f in s.text_styles.values_mut() {
                f.size *= 1.1;
            }
            s.spacing.item_spacing = egui::vec2(8.0, 6.0);
            s.visuals.panel_fill = Color32::from_rgb(24, 26, 29);
            s.visuals.selection.bg_fill = Color32::from_rgb(38, 92, 150);
        });
        Self { datos, error: None, por_guardar: false, por_minimizar: de_fondo }
    }
}

fn opcion(ui: &mut egui::Ui, nombre: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(ANCHO_NOMBRE, 20.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(ANCHO_NOMBRE);
            ui.label(nombre);
        });
        control(ui);
    });
}

impl eframe::App for Ajustes {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        if std::mem::take(&mut self.por_minimizar) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        let antes = self.datos.config.lock().unwrap().clone();
        let mut c = antes.clone();
        let lecturas = self.datos.lecturas.lock().unwrap().clone();
        let aviso = self.datos.aviso_fps.lock().unwrap().clone();

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                // Hueco para que la barra de desplazamiento no tape los valores.
                ui.set_max_width(ui.available_width() - 12.0);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut c.visible, RichText::new("Mostrar en pantalla").strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new("Ctrl+Alt+O").color(TENUE));
                    });
                });
                if let Some(a) = &aviso {
                    ui.colored_label(Color32::from_rgb(255, 200, 87), a);
                }
                ui.separator();

                for g in GRUPOS {
                    let [_, r, v, a] = g.color.to_be_bytes();
                    ui.add_space(4.0);
                    ui.label(RichText::new(g.nombre).strong().color(Color32::from_rgb(r, v, a)));
                    for &m in g.metricas {
                        ui.horizontal(|ui| {
                            let mut si = c.metricas.contains(&m);
                            if ui.checkbox(&mut si, m.nombre()).changed() {
                                if si {
                                    c.metricas.insert(m);
                                } else {
                                    c.metricas.remove(&m);
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let valor = lecturas.get(&m).copied();
                                let texto = RichText::new(m.formatear(valor)).monospace();
                                let r = ui.label(texto.color(if valor.is_none() { TENUE } else { Color32::from_rgb(232, 234, 237) }));
                                if valor.is_none() {
                                    r.on_hover_text(if m.es_fps() {
                                        "Aparece cuando el programa activo dibuja fotogramas"
                                    } else {
                                        "Este equipo no da el dato"
                                    });
                                }
                            });
                        });
                    }
                }

                ui.add_space(4.0);
                ui.separator();
                opcion(ui, "Posición", |ui| {
                    let nombre = |e| match e {
                        Esquina::ArribaIzquierda => "Arriba a la izquierda",
                        Esquina::ArribaDerecha => "Arriba a la derecha",
                        Esquina::AbajoIzquierda => "Abajo a la izquierda",
                        Esquina::AbajoDerecha => "Abajo a la derecha",
                    };
                    egui::ComboBox::from_id_salt("esquina").width(190.0).selected_text(nombre(c.esquina)).show_ui(ui, |ui| {
                        for e in [
                            Esquina::ArribaIzquierda,
                            Esquina::ArribaDerecha,
                            Esquina::AbajoIzquierda,
                            Esquina::AbajoDerecha,
                        ] {
                            ui.selectable_value(&mut c.esquina, e, nombre(e));
                        }
                    });
                });
                opcion(ui, "Tamaño", |ui| {
                    ui.add(egui::Slider::new(&mut c.tamano, 10.0..=40.0).step_by(1.0));
                });
                opcion(ui, "Fondo", |ui| {
                    ui.add(egui::Slider::new(&mut c.fondo, 0.0..=100.0).step_by(5.0).suffix(" %"));
                });
                opcion(ui, "Actualizar cada", |ui| {
                    for (ms, t) in [(500, "0,5 s"), (1000, "1 s"), (2000, "2 s")] {
                        ui.selectable_value(&mut c.intervalo_ms, ms, t);
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Minimiza la ventana para seguir viendo el panel. Al cerrarla, se quita.").color(TENUE));
                if crate::actualizar::lista() {
                    ui.label(RichText::new("Versión nueva instalada: se usará la próxima vez que abras Monitor.").color(TENUE));
                }
                if let Some(e) = &self.error {
                    ui.colored_label(Color32::from_rgb(255, 107, 107), e);
                }
            });
        });

        if c != antes {
            let mut g = self.datos.config.lock().unwrap();
            // El atajo puede haber cambiado la visibilidad mientras se dibujaba.
            if c.visible == antes.visible {
                c.visible = g.visible;
            }
            *g = c;
            drop(g);
            self.datos.avisar();
            self.por_guardar = true;
        }
        // Al arrastrar un control se guarda una sola vez, al soltarlo.
        if self.por_guardar && !ui.input(|i| i.pointer.any_down()) {
            self.por_guardar = false;
            let r = self.datos.config.lock().unwrap().guardar();
            self.error = r.err().map(|e| format!("No se han podido guardar los ajustes: {e}"));
        }
    }
}
