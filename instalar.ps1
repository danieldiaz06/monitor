# Instala Monitor en Archivos de programa, con acceso en el menú Inicio.
# En el ZIP de la descarga monitor.exe viene al lado; desde el código fuente, se compila.
param([switch]$Desinstalar, [switch]$Copiar)
$ErrorActionPreference = 'Stop'
$destino = Join-Path $env:ProgramFiles 'Monitor'
$exe = Join-Path $destino 'monitor.exe'
$tarea = 'Monitor'
$hecho = Join-Path $PSScriptRoot 'monitor.exe'
$origen = if (Test-Path $hecho) { $hecho } else { Join-Path $PSScriptRoot 'target\release\monitor.exe' }
$acceso = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Monitor.lnk'

if (-not ($Desinstalar -or $Copiar -or (Test-Path $hecho))) {
    Push-Location $PSScriptRoot
    try { cargo build --release } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw 'No se ha podido compilar.' }
}

$yo = New-Object Security.Principal.WindowsPrincipal ([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $yo.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $modo = if ($Desinstalar) { '-Desinstalar' } else { '-Copiar' }
    $p = Start-Process powershell -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" $modo"
    if ($p.ExitCode -ne 0) { throw 'No se ha podido completar.' }
    if ($Desinstalar) { 'Monitor desinstalado.' } else { 'Monitor instalado. Búscalo en el menú Inicio.' }
    return
}

Get-Process monitor -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | ForEach-Object { $_ | Stop-Process -Force; $_.WaitForExit() }
if ($Desinstalar) {
    Unregister-ScheduledTask -TaskName $tarea -Confirm:$false -ErrorAction SilentlyContinue
    Remove-Item $acceso, $exe -Force -ErrorAction SilentlyContinue
    if (Test-Path $destino) { Remove-Item $destino }
    return
}
New-Item -ItemType Directory -Force $destino | Out-Null
Copy-Item $origen $exe -Force
Unblock-File $exe
$l = (New-Object -ComObject WScript.Shell).CreateShortcut($acceso)
$l.TargetPath = $exe
$l.WorkingDirectory = $destino
$l.Description = 'FPS, uso y temperatura de los componentes'
$l.Save()

# Tarea sin horario: deja que Juegos abra Monitor sin el aviso de administrador, que no se puede aceptar con un mando.
$quien = [Security.Principal.WindowsIdentity]::GetCurrent().Name
Register-ScheduledTask -TaskName $tarea -Force -Description 'Abre Monitor en segundo plano cuando lo pide Juegos.' `
    -Action (New-ScheduledTaskAction -Execute $exe -Argument '--fondo' -WorkingDirectory $destino) `
    -Principal (New-ScheduledTaskPrincipal -UserId $quien -LogonType Interactive -RunLevel Highest) `
    -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit 0 -Priority 5) | Out-Null
