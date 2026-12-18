# Everyrusthing

Buscador de archivos y aplicaciones para Windows escrito en Rust, pensado para gastar muy poca memoria. El ejecutable se llama **Lince** (`lince.exe`, unos 340 KB, sin dependencias externas).

Sustituye a la búsqueda del menú Inicio: pulsa **Win+S** o empieza a escribir con el menú Inicio abierto y aparece una barra abajo al centro con apps, carpetas y archivos.

## Cómo funciona

- Lee la tabla de archivos de cada disco NTFS (`FSCTL_ENUM_USN_DATA`), como hace Everything, en lugar de recorrer carpetas. Indexa medio millón de entradas en unos 4-5 segundos.
- Sigue los cambios en vivo con el diario USN (`FSCTL_READ_USN_JOURNAL`), así que el índice siempre está al día sin volver a escanear.
- Guarda el índice de forma compacta: un arreglo por campo (padre, desplazamiento del nombre, longitud y tipo) más un único bloque de nombres en UTF-8. No guarda tamaños ni fechas.
- No indexa carpetas que nadie busca (WinSxS, cachés de navegadores, temporales, papelera...). Así ahorra memoria y quita ruido de los resultados.
- Las apps salen de la carpeta "Todas las aplicaciones" de Inicio (`shell:AppsFolder`), incluidas las de la Tienda.
- La búsqueda ignora mayúsculas y tildes (`musica` encuentra `Música`).
- Cuando la ventana está oculta, devuelve la memoria a Windows.

Proyecto independiente: no usa código de Everything ni tiene relación con voidtools. Solo sigue el mismo principio (leer la MFT y el diario USN), que está documentado por Microsoft.

## Uso

| Acción | Tecla |
|---|---|
| Abrir / cerrar | Win+S, o escribir con el menú Inicio abierto |
| Moverse por los resultados | ↑ ↓, RePág, AvPág |
| Abrir | Intro o clic |
| Abrir la carpeta que lo contiene | Ctrl+Intro, Mayús+Intro o clic derecho |
| Cerrar | Esc o hacer clic fuera |

Sintaxis de búsqueda:

- Varias palabras: tienen que aparecer todas (`informe 2026`).
- `*.pdf`: por extensión o comodín.
- `carpeta\ nombre`: busca `nombre` solo dentro de rutas que contengan `carpeta`.

## Memoria (medida en el mismo PC, Windows 11 26300)

| | Lince | Everything 1.4.1.1032 |
|---|---|---|
| Discos indexados | C: y D: (493 000 entradas) | Solo D: (63 000). En C: falla: `failed to read NTFS boot sector: 50` |
| Memoria en el Administrador de tareas (conjunto de trabajo privado), en reposo | **1,5 MB** | 7,1 MB |
| Memoria reservada (commit) | 24,8 MB | 10,2 MB |
| Tiempo de indexado | 4,6 s | — |
| Tiempo por búsqueda | 5-20 ms | — |

Everything lee el sector de arranque del disco en bruto, y en esta versión de Windows eso falla en C:. Lince usa la vía de `DeviceIoControl`, que sí funciona.

La memoria reservada de Lince es mayor porque cubre dos discos; con solo D: su índice ocupa unos 2 MB.

## Instalar

Requisitos: Windows 10/11, discos NTFS y permisos de administrador, que hacen falta para leer la tabla de archivos.

1. Compila con Rust (`stable-x86_64-pc-windows-gnu` o MSVC):
   ```
   cargo build --release
   ```
2. En PowerShell como administrador:
   ```
   powershell -ExecutionPolicy Bypass -File instalar.ps1
   ```
   Copia `lince.exe` a `C:\Program Files\Lince` y crea la tarea programada `\Lince\Lince`. Esa tarea lo abre al iniciar sesión, con privilegios elevados.

Para quitarlo: `desinstalar.ps1`, también como administrador.

Aunque Lince corre como administrador, todo lo que abre se lanza a través del Explorador, así que los programas se abren con permisos normales.

## Pruebas

```
cargo test --release
```

Para medir el indexado en otro PC (como administrador):

```
lince.exe --stats informe.txt
```

## Límites

- Solo discos NTFS. No indexa unidades de red, USB en FAT/exFAT ni ReFS.
- Busca por nombre, no por contenido.
- No ordena por tamaño ni por fecha, porque no guarda esos datos.
