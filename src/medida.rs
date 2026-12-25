//! De los instantes de cada fotograma a FPS, tiempo por fotograma y 1 % más bajo.

use std::collections::VecDeque;

pub const SEGUNDO: i64 = 10_000_000; // en unidades de 100 ns
pub const HISTORIAL: i64 = 10 * SEGUNDO;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Medida {
    pub fps: f64,
    pub ms: f64,
    pub uno_bajo: Option<f64>,
}

pub fn medir(tiempos: &VecDeque<i64>, ahora: i64) -> Option<Medida> {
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
