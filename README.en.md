# Monitor

[Leer en español](README.md)

Shows FPS plus component usage and temperatures in a corner of the screen, in the style of MSI Afterburner. You choose
what is displayed. For Windows 10/11 and Linux (Rust) and Android (Kotlin, no libraries). The interface is in Spanish.

It covers frames (FPS, frame time, 1% low), NVIDIA GPU (AMD too on Linux), CPU, memory and system disk. On Android: display
refresh rate, CPU frequency and thermal status, memory, battery and network speed.

## Install on Windows

1. **[Download Monitor.zip](https://github.com/danieldiaz06/monitor/releases/latest/download/Monitor.zip)** and extract it to a folder.
2. Open `Instalar.cmd`. It asks for administrator permission once.

The app goes to Program Files and appears in the Start menu as **Monitor**. It is not signed, so Windows may warn you
before opening it. To remove it, open `Desinstalar.cmd`.

### From source

You need [Rust](https://rustup.rs). From the project folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\instalar.ps1
```

This builds the app and installs it the same way. Run it with `-Desinstalar` to remove it.

## Install on Linux

1. **[Download Monitor-x86_64](https://github.com/danieldiaz06/monitor/releases/latest/download/Monitor-x86_64)** into a folder of yours, such as `~/.local/bin`.
2. Make it executable and open it: `chmod +x Monitor-x86_64 && ./Monitor-x86_64`.

No administrator rights needed. It requires glibc 2.35 or later and, on Wayland, XWayland. `--leer` prints one reading in
the terminal, to see which values your computer provides.

## Install on Android

**[Download Monitor.apk](https://github.com/danieldiaz06/monitor/releases/latest/download/Monitor.apk)** (Android 8 or later) and open it. The first time you show the
overlay, Android asks for permission to draw over other apps.

![Monitor on Android: settings and overlay](docs/android.png)

## Automatic updates

When it opens and every 6 hours it checks this repository's releases, downloads a new version, verifies its SHA-256 and
uses it the next time you open Monitor. Linux needs `curl`. On Android the first update asks for permission; from
Android 12 on, later ones install themselves. It connects to GitHub for that and sends no data.

## Use

On Windows it asks for administrator rights, which Windows requires to measure FPS and read the CPU temperature.
**Ctrl+Alt+O** shows or hides the overlay. Minimise the settings window to keep the overlay; closing it quits.

## With Juegos (Windows)

The console mode of [Juegos](https://github.com/danieldiaz06/juegos), my games library, shows these values and changes
the overlay settings. While Juegos is open, the overlay only shows over the game in front. If Juegos opened Monitor, both
close together. The installer adds an on-demand scheduled task, **Monitor**, so Juegos can open it without the
administrator prompt. `-Desinstalar` removes it too.

## Limits

- Windows: CPU temperature uses Lenovo's interface (tested on a LOQ 15IAX9). Other brands show `--`.
- Windows: NVIDIA GPUs only. Linux: no Intel GPUs.
- Linux: FPS of the active window if it uses X11 or XWayland, as Steam and Proton games do. Native Wayland programs cannot
  be measured. Tested on a virtual display, not on every desktop.
- Android does not let an app measure the FPS, GPU or CPU usage of others.
- The overlay is not visible in exclusive fullscreen; use borderless windowed mode.
- Browsers show no FPS, because they draw from another process.

FPS are counted from Windows events (ETW) or, on Linux, the X11 Present extension, with nothing injected into the game.

[MIT](LICENSE) license.
