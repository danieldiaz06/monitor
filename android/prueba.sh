#!/bin/bash
# Prueba en el emulador de GitHub Actions: instala, pone el panel y guarda capturas.
set -e
P=com.misapps.monitor
mkdir -p capturas
adb install -r "$1"
adb shell appops set $P SYSTEM_ALERT_WINDOW allow
adb shell pm grant $P android.permission.POST_NOTIFICATIONS
adb logcat -c
adb shell am start -W -n $P/.MainActivity
sleep 3
# Pulsa «Mostrar el panel» buscándolo en la pantalla.
# Con la pantalla en movimiento, a la primera no siempre sale.
for _ in 1 2 3 4 5 6; do adb shell uiautomator dump /sdcard/v.xml | grep -q dumped && break; sleep 1; done
read -r a b c d < <(adb shell cat /sdcard/v.xml | tr '>' '\n' | grep 'Mostrar el panel' | sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/')
adb shell input tap $(((a + c) / 2)) $(((b + d) / 2))
sleep 3
adb exec-out screencap -p > capturas/ajustes.png
adb shell input keyevent HOME
sleep 3
adb exec-out screencap -p > capturas/panel.png
adb shell dumpsys activity services $P | grep -q isForeground=true
if adb logcat -d -s AndroidRuntime:E | grep "$P"; then exit 1; fi
