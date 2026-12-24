# Monitor

[Read in English](README.en.md)

Muestra en una esquina de la pantalla los FPS y el uso y la temperatura de los componentes, al estilo de MSI
Afterburner. Se elige qué datos aparecen. Hecho en Rust, para Windows 10 y 11.

| Componente | Datos |
| --- | --- |
| Fotogramas | FPS, tiempo por fotograma, 1 % más bajo |
| Gráfica (NVIDIA) | temperatura, uso, frecuencia, consumo, memoria |
| Procesador | temperatura, uso, frecuencia |
| Memoria | uso, GB ocupados |
| Disco del sistema | temperatura, uso |

## Instalación

1. **[Descarga Monitor.zip](https://github.com/danieldiaz06/monitor/releases/latest/download/Monitor.zip)** y extráelo en una carpeta.
2. Abre `Instalar.cmd`. Pide permiso de administrador una vez.

La app se copia en Archivos de programa y aparece en el menú Inicio como **Monitor**. Como no está firmada, Windows
puede avisar antes de abrirla. Para quitarla, abre `Desinstalar.cmd`.

### Desde el código fuente

Hace falta [Rust](https://rustup.rs). Desde la carpeta del proyecto:

```powershell
powershell -ExecutionPolicy Bypass -File .\instalar.ps1
```

Compila la app y la instala igual. Para quitarla, el mismo comando con `-Desinstalar`.

## Uso

Pide permisos de administrador porque Windows los exige para medir los FPS y leer la temperatura de la CPU.
Con `--sin-admin` se abre sin ellos y esos datos salen como `--`.

- **Ctrl+Alt+O** muestra u oculta el panel.
- Al minimizar los ajustes, el panel sigue. Al cerrarlos, la app termina.
- La configuración se guarda en `%APPDATA%\Monitor\config.toml`.

## Con Juegos

El modo consola de [Juegos](https://github.com/danieldiaz06/juegos), mi biblioteca de juegos, enseña estos datos y cambia los ajustes del panel.
Monitor publica las lecturas en memoria compartida (solo lectura para las demás apps) y aplica los cambios de
`config.toml` al momento. Con `--fondo` se abre con los ajustes minimizados.

El instalador crea una tarea programada sin horario, **Monitor**, para que Juegos pueda abrirlo sin el aviso de
administrador. `-Desinstalar` también la quita.

## Límites

- La temperatura de la CPU se lee por la interfaz de Lenovo (probado en un LOQ 15IAX9). En otras marcas sale `--`.
- La gráfica tiene que ser NVIDIA. No se leen las AMD ni las Intel.
- El panel es una ventana normal: en pantalla completa exclusiva no se ve. Hay que usar ventana sin bordes.
- Los FPS son los del programa en primer plano. En los navegadores no salen, porque dibujan desde otro proceso.

## Cómo funciona

Los FPS se cuentan con los eventos que emite Windows (ETW) cada vez que un programa presenta un fotograma, sin
inyectar nada en el juego. La gráfica se lee con NVML y el resto con contadores de Windows. No usa la red.

Licencia [MIT](LICENSE).
