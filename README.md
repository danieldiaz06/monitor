# Monitor

[Read in English](README.en.md)

Muestra en una esquina de la pantalla los FPS y el uso y la temperatura de los componentes, al estilo de MSI
Afterburner. Se elige qué datos aparecen. Para Windows 10/11 y Linux (en Rust) y para Android (en Kotlin, sin librerías).

En Windows y Linux:

| Componente | Datos |
| --- | --- |
| Fotogramas | FPS, tiempo por fotograma, 1 % más bajo |
| Gráfica (NVIDIA; en Linux también AMD) | temperatura, uso, frecuencia, consumo, memoria |
| Procesador | temperatura, uso, frecuencia |
| Memoria | uso, GB ocupados |
| Disco del sistema | temperatura, uso |

En Android: frecuencia de la pantalla, frecuencia y estado térmico del procesador, memoria, batería (temperatura, carga y
consumo) y velocidad de la red.

## Instalación en Windows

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

## Instalación en Linux

1. **[Descarga Monitor-x86_64](https://github.com/danieldiaz06/monitor/releases/latest/download/Monitor-x86_64)** y guárdalo en una carpeta tuya, por ejemplo `~/.local/bin`.
2. Dale permiso y ábrelo: `chmod +x Monitor-x86_64 && ./Monitor-x86_64`.

No hacen falta permisos de administrador. Necesita glibc 2.35 o posterior (Ubuntu 22.04, Debian 12, Fedora 36, Arch…) y,
en Wayland, XWayland. `./Monitor-x86_64 --leer` escribe una lectura en el terminal, para ver qué datos da tu equipo.

## Instalación en Android

**[Descarga Monitor.apk](https://github.com/danieldiaz06/monitor/releases/latest/download/Monitor.apk)** (Android 8 o posterior) y ábrelo. La primera vez que muestres el
panel, Android pide permiso para ponerlo sobre las demás apps.

![Monitor en Android: los ajustes y el panel](docs/android.png)

## Actualización automática

Al abrirse y cada 6 horas, mira en las *Releases* de este repositorio si hay una versión nueva. Si la hay, la descarga,
comprueba su SHA-256 y la usa la próxima vez que abras Monitor. En Linux necesita `curl`. En Android, la primera vez pide
permiso; desde Android 12 las siguientes se instalan solas. Para eso se conecta a GitHub; no envía ningún dato.

## Uso

En Windows pide permisos de administrador porque Windows los exige para medir los FPS y leer la temperatura de la CPU.
Con `--sin-admin` se abre sin ellos y esos datos salen como `--`.

- **Ctrl+Alt+O** muestra u oculta el panel.
- Al minimizar los ajustes, el panel sigue. Al cerrarlos, la app termina.
- La configuración se guarda en `%APPDATA%\Monitor\config.toml` (en Linux, `~/.config/monitor/config.toml`).

## Con Juegos (Windows)

El modo consola de [Juegos](https://github.com/danieldiaz06/juegos), mi biblioteca de juegos, enseña estos datos y cambia los ajustes del panel.
Monitor publica las lecturas en memoria compartida (solo lectura para las demás apps) y aplica los cambios de
`config.toml` al momento. Con `--fondo` se abre con los ajustes minimizados.

Mientras Juegos está abierta, el panel solo sale sobre el juego que esté delante. Si a Monitor lo abrió Juegos, se cierra con ella.

El instalador crea una tarea programada sin horario, **Monitor**, para que Juegos pueda abrirlo sin el aviso de
administrador. `-Desinstalar` también la quita.

## Límites

En Windows:

- La temperatura de la CPU se lee por la interfaz de Lenovo (probado en un LOQ 15IAX9). En otras marcas sale `--`.
- La gráfica tiene que ser NVIDIA. No se leen las AMD ni las Intel.
- El panel es una ventana normal: en pantalla completa exclusiva no se ve. Hay que usar ventana sin bordes.
- Los FPS son los del programa en primer plano. En los navegadores no salen, porque dibujan desde otro proceso.

En Linux:

- Los FPS son los de la ventana activa si usa X11 o XWayland, como los juegos de Steam y Proton. Los programas nativos de
  Wayland no se pueden medir.
- Las gráficas Intel no dan datos.
- El panel y los FPS están probados en una pantalla virtual, no en un equipo con cada escritorio.

En Android no se pueden medir los FPS, la gráfica ni el uso del procesador de otras apps: el sistema no lo permite.

## Cómo funciona

En Windows los FPS se cuentan con los eventos que emite el sistema (ETW) cada vez que un programa presenta un fotograma, sin
inyectar nada en el juego. La gráfica se lee con NVML y el resto con contadores de Windows.

En Linux los cuenta la extensión Present de X11, que avisa de cada fotograma de una ventana. Lo demás sale de `/proc`,
`/sys` y `nvidia-smi`. El código propio de Linux está en [`src/linux/`](src/linux) y el de Android en [`android/`](android).

Licencia [MIT](LICENSE).
