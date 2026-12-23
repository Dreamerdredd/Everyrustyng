# Quita Lince: cierra el proceso, borra la tarea de inicio y la carpeta. Ejecutar como administrador.
Get-Process lince -ErrorAction SilentlyContinue | Stop-Process -Force
Unregister-ScheduledTask -TaskPath '\Lince\' -TaskName 'Lince' -Confirm:$false -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:ProgramFiles 'Lince') -Recurse -Force -ErrorAction SilentlyContinue
'Lince desinstalado.'
