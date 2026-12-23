# ES: Quita Lince: lo cierra y borra la tarea de inicio y la carpeta, con los ajustes. Ejecutar como administrador.
# EN: Removes Lince: closes it and deletes the startup task and the folder, including settings. Run it as administrator.
Get-Process lince -ErrorAction SilentlyContinue | Stop-Process -Force -PassThru | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
Unregister-ScheduledTask -TaskPath '\Lince\' -TaskName 'Lince' -Confirm:$false -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:ProgramFiles 'Lince') -Recurse -Force -ErrorAction SilentlyContinue
'Lince desinstalado. / Lince has been removed.'
