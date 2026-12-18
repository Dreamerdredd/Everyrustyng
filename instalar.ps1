# Instala Lince: copia el exe a Program Files y crea la tarea que lo abre al iniciar sesion
# (como administrador, necesario para leer los discos). Ejecutar como administrador.
$ErrorActionPreference = 'Stop'
$src = Join-Path $PSScriptRoot 'target\release\lince.exe'
$dir = 'C:\Program Files\Lince'
Get-Process lince -ErrorAction SilentlyContinue | Stop-Process -Force
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item $src "$dir\lince.exe" -Force

$user = "$env:USERDOMAIN\$env:USERNAME"
$action = New-ScheduledTaskAction -Execute "$dir\lince.exe"
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
# Prioridad 4 = normal (la 7 por defecto haria lenta la ventana).
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit 0 -Priority 4 -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskPath '\Lince\' -TaskName 'Lince' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskPath '\Lince\' -TaskName 'Lince'
Start-Sleep -Seconds 2
if (Get-Process lince -ErrorAction SilentlyContinue) { 'Lince instalado y abierto.' } else { 'ERROR: Lince no arranco.' }
