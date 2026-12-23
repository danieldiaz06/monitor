# Compila Monitor y lo instala en Archivos de programa, con acceso en el menú Inicio.
param([switch]$Desinstalar, [switch]$Copiar)
$ErrorActionPreference = 'Stop'
$destino = Join-Path $env:ProgramFiles 'Monitor'
$exe = Join-Path $destino 'monitor.exe'
$acceso = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Monitor.lnk'

if (-not ($Desinstalar -or $Copiar)) {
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
    Remove-Item $acceso, $exe -Force -ErrorAction SilentlyContinue
    if (Test-Path $destino) { Remove-Item $destino }
    return
}
New-Item -ItemType Directory -Force $destino | Out-Null
Copy-Item (Join-Path $PSScriptRoot 'target\release\monitor.exe') $exe -Force
$l = (New-Object -ComObject WScript.Shell).CreateShortcut($acceso)
$l.TargetPath = $exe
$l.WorkingDirectory = $destino
$l.Description = 'FPS, uso y temperatura de los componentes'
$l.Save()
