//! Qué se escribe en el panel y dónde, igual en Windows y en Linux.

use crate::datos::{Config, GRUPOS, Lecturas};

/// Caracteres que ocupa cada dato, para que las columnas no bailen al cambiar las cifras.
const ANCHO_ETIQUETA: usize = 4;
const ANCHO_DATO: usize = 9;

pub struct Trozo {
    pub fila: usize,
    pub columna: usize,
    pub texto: String,
    pub color: u32,
}

/// Coloca los datos elegidos: una fila por componente, con cada dato alineado a la derecha.
pub fn componer(config: &Config, l: &Lecturas) -> Vec<Trozo> {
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
