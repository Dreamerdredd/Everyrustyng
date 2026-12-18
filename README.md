# Everyrusthing

Buscador de archivos, aplicaciones y ajustes para Windows escrito en Rust, pensado para gastar muy poca memoria. El ejecutable se llama **Lince** (`lince.exe`, unos 400 KB, sin dependencias externas).

Sustituye a la búsqueda del menú Inicio: pulsa **Win+S** o empieza a escribir con el menú Inicio abierto y aparece una barra abajo al centro.

## Qué encuentra

- **Aplicaciones** del menú Inicio, también las de la Tienda, cada una con su propio icono.
- **Archivos y carpetas** de todos los discos NTFS, con el mismo icono que muestra el Explorador.
- **Configuración de Windows**: Wi-Fi, Bluetooth, pantalla, sonido, Windows Update, aplicaciones de inicio y más. También herramientas clásicas como Administrador de dispositivos, Servicios, Variables de entorno o Panel de control.
- **Calculadora**: escribe `2+3*4`, `(1,5+1)x2` o `2^10`; Intro copia el resultado.

Cada resultado lleva a la derecha qué es: Aplicación, Programa, Carpeta, Acceso directo, Script, Instalador, Archivo PDF, Configuración…

## Uso

| Acción | Tecla |
|---|---|
| Abrir / cerrar | Win+S, o escribir con el menú Inicio abierto |
| Moverse por los resultados | ↑ ↓, RePág, AvPág |
| Abrir | Intro o clic |
| Abrir la carpeta que lo contiene | Ctrl+Intro, Mayús+Intro o clic derecho |
| Ejecutar como administrador | Ctrl+Mayús+Intro |
| Copiar la ruta (o el resultado de la calculadora) | Ctrl+C |
| Cerrar | Esc o hacer clic fuera |

Sintaxis de búsqueda:

- Varias palabras: tienen que aparecer todas (`informe 2026`).
- `*.pdf`: por extensión o comodín.
- `carpeta\ nombre`: busca `nombre` solo dentro de rutas que contengan `carpeta`.
- Siglas para apps: `vsc` encuentra Visual Studio Code.
- Sin mayúsculas ni tildes: `musica` encuentra `Música`.

## Cómo funciona

- Lee la tabla de archivos de cada disco NTFS (`FSCTL_ENUM_USN_DATA`), como hace Everything, en lugar de recorrer carpetas. Indexa medio millón de entradas en menos de 2 segundos.
- Sigue los cambios en vivo con el diario USN (`FSCTL_READ_USN_JOURNAL`), así que el índice siempre está al día sin volver a escanear.
- Guarda el índice de forma compacta:
  - un arreglo por campo (padre, posición del nombre, longitud y tipo);
  - un único bloque de nombres en UTF-8, donde los repetidos (`index.js`, `desktop.ini`, `LICENSE`…) se guardan una sola vez;
  - sin tamaños ni fechas.
- No indexa carpetas que nadie busca (WinSxS, cachés de navegadores, temporales, papelera...). Así ahorra memoria y quita ruido de los resultados.
- Los iconos se piden a Windows solo para las filas visibles y se liberan al cerrar la barra.
- La lista de ajustes y la calculadora están dentro del ejecutable: no ocupan memoria mientras no se usan.
- Cuando la barra está oculta, devuelve la memoria a Windows.

Proyecto independiente: no usa código de Everything ni tiene relación con voidtools. Solo sigue el mismo principio (leer la MFT y el diario USN), que está documentado por Microsoft.

## Memoria (medida en el mismo PC, Windows 11 26300)

| | Lince 1.0 | Everything 1.4.1.1032 |
|---|---|---|
| Discos indexados | C: y D: (494 000 entradas) | Solo D: (63 000). En C: falla: `failed to read NTFS boot sector: 50` |
| Memoria en el Administrador de tareas (conjunto de trabajo privado), en reposo | **0,1 MB** | 7,1 MB |
| Memoria reservada (commit) | 22-27 MB | 10,2 MB |
| Tamaño del índice | 16,9 MB | — |
| Tiempo de indexado | 1,8 s | — |
| Tiempo por búsqueda | 5-30 ms | — |

Everything lee el sector de arranque del disco en bruto, y en esta versión de Windows eso falla en C:. Lince usa la vía de `DeviceIoControl`, que sí funciona.

La memoria reservada de Lince es mayor porque cubre dos discos; con solo D: su índice ocupa 1,5 MB.

## Instalar

Requisitos: Windows 10/11, discos NTFS y permisos de administrador, que hacen falta para leer la tabla de archivos.

**Desde la release:**

1. Descarga `lince.exe` e `instalar.ps1` de la última release y ponlos en la misma carpeta.
2. Abre PowerShell como administrador en esa carpeta y ejecuta:
   ```
   powershell -ExecutionPolicy Bypass -File instalar.ps1
   ```

**Compilando:** `cargo build --release` (con `stable-x86_64-pc-windows-gnu` o MSVC) y después el mismo `instalar.ps1`.

El instalador copia `lince.exe` a `C:\Program Files\Lince` y crea la tarea programada `\Lince\Lince`. Esa tarea lo abre al iniciar sesión, con privilegios elevados.

Para quitarlo: `desinstalar.ps1`, también como administrador.

Aunque Lince corre como administrador, todo lo que abre se lanza a través del Explorador, así que los programas se abren con permisos normales. La excepción es Ctrl+Mayús+Intro, que lo abre como administrador a propósito.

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
