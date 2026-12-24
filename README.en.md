# Monitor

[Leer en español](README.md)

Shows FPS plus component usage and temperatures in a corner of the screen, in the style of MSI Afterburner. You choose
what is displayed. Written in Rust for Windows 10 and 11. The interface is in Spanish.

It covers frames (FPS, frame time, 1% low), NVIDIA GPU, CPU, memory and system disk.

## Install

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

## Use

It asks for administrator rights, which Windows requires to measure FPS and read the CPU temperature.
**Ctrl+Alt+O** shows or hides the overlay. Minimise the settings window to keep the overlay; closing it quits.

## With Juegos

The console mode of [Juegos](https://github.com/danieldiaz06/juegos), my games library, shows these values and changes
the overlay settings. The installer adds an on-demand scheduled task, **Monitor**, so Juegos can open it without the
administrator prompt. `-Desinstalar` removes it too.

## Limits

- CPU temperature uses Lenovo's interface (tested on a LOQ 15IAX9). Other brands show `--`.
- NVIDIA GPUs only.
- The overlay is not visible in exclusive fullscreen; use borderless windowed mode.
- Browsers show no FPS, because they draw from another process.

FPS are counted from Windows events (ETW), with nothing injected into the game. It does not use the network.

[MIT](LICENSE) license.
