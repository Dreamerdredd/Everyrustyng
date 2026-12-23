# Everyrusthing

Buscador de archivos, aplicaciones y ajustes para Windows escrito en Rust, pensado para gastar muy poca memoria. El ejecutable se llama **Lince** (`lince.exe`, unos 700 KB, sin dependencias externas).

Sustituye a la búsqueda del menú Inicio: pulsa **Win+S** o empieza a escribir con el menú Inicio abierto y aparece una barra abajo al centro. La barra se puede mover y estirar.

## Qué encuentra

- **Aplicaciones** del menú Inicio, también las de la Tienda, cada una con su propio icono.
- **Archivos y carpetas** de cualquier disco del PC, interno o USB y con cualquier formato (NTFS, exFAT, FAT32, ReFS), con el mismo icono que muestra el Explorador.
- **Configuración de Windows**: Wi-Fi, Bluetooth, pantalla, sonido, Windows Update, aplicaciones de inicio y más. También herramientas clásicas como Administrador de dispositivos, Servicios, Variables de entorno o Panel de control.
- **Calculadora**: escribe `2+3*4`, `(1,5+1)x2` o `2^10`; Intro copia el resultado.

Cada resultado lleva a la derecha qué es: Aplicación, Programa, Carpeta, Acceso directo, Script, Instalador, Archivo PDF, Configuración…

## Uso

| Acción | Tecla |
|---|---|
| Abrir / cerrar la barra | **Win+S**, o escribir con el menú Inicio abierto |
| Moverse por los resultados | Tab y Mayús+Tab, ↑ ↓, RePág, AvPág o la rueda |
| Abrir | Intro, **Ctrl+Espacio** o clic |
| Abrir directamente el resultado 1 a 9 | Ctrl+1 … Ctrl+9 |
| Abrir la carpeta que lo contiene | **Ctrl+Intro**, Mayús+Intro o clic derecho |
| Ejecutar como administrador | **Ctrl+Mayús+Intro** |
| Copiar la ruta (o el resultado de la calculadora) | **Ctrl+C** |
| Configuración | **Ctrl+,** o el engranaje |
| Cerrar | Esc, la X o el mismo atajo que la abre |

Los atajos en negrita se pueden cambiar.

- **Al abrir algo**, la barra avisa («Abriendo…»), espera un momento y se desvanece. Si la tocas mientras tanto, se queda.
- **Al tocar cualquier otra parte** de la pantalla, se cierra.
- **Al pasar el ratón por un resultado** salen botones para abrir su carpeta, copiar la ruta o ejecutarlo como administrador.
- **Moverla:** arrástrala desde la lupa o desde el pie. Recuerda el sitio.
- **Cambiar el tamaño:** arrastra los lados (ancho) o el borde de arriba o de abajo (filas).

Sintaxis de búsqueda:

- Varias palabras: tienen que aparecer todas (`informe 2026`).
- `*.pdf`: por extensión o comodín.
- `carpeta\ nombre`: busca `nombre` solo dentro de rutas que contengan `carpeta`.
- Siglas para apps: `vsc` encuentra Visual Studio Code.
- Sin mayúsculas ni tildes: `musica` encuentra `Música`.

## Configuración

Se abre con el engranaje, con Ctrl+, o buscando «lince». Tiene cuatro pestañas y cada cambio se aplica al momento. También se maneja entera con el teclado: ↑ ↓ para moverse, ← → para cambiar, Intro para pulsar y Esc para volver.

**Atajos**

- **Preajuste de atajos**, pensados para no separar los dedos:

  | | Clásico | Mano izquierda | Fila central |
  |---|---|---|---|
  | Mostrar la barra | Win+S | Alt+Espacio | Alt+Espacio |
  | Abrir | Ctrl+Espacio | Ctrl+Espacio | Ctrl+J |
  | Abrir su carpeta | Ctrl+Intro | Ctrl+D | Ctrl+K |
  | Como administrador | Ctrl+Mayús+Intro | Ctrl+E | Ctrl+L |
  | Copiar la ruta | Ctrl+C | Ctrl+C | Ctrl+C |
  | Configuración | Ctrl+, | Ctrl+G | Ctrl+, |

  *Mano izquierda* deja la derecha en el ratón. *Fila central* pone abrir, carpeta y administrador en J, K y L.
- **Cada atajo por separado:** pulsa su fila y después las teclas nuevas. Avisa si ya está en uso y no deja elegir los que estropearían otros programas (Ctrl+C global, Alt+F4…).

**Aspecto**

- Una pantalla en miniatura enseña cómo queda la barra: arrástrala ahí a donde la quieras.
- **Ancho**, **resultados a la vista** y **tamaño del texto**, con deslizadores.
- **Posición** (abajo, centro, arriba o libre) y **tema** oscuro o claro.

**Comportamiento**

- **Al abrir algo, la barra…** se va con suavidad (de serie), se cierra al momento o se queda.
- **Cerrar al tocar fuera**, **buscar desde el menú Inicio** y **siempre encima**: encendidos de serie, se pueden apagar.

**Discos**

- Elige en cuáles buscar. El índice de un disco apagado no ocupa nada.

Se guarda en `lince.ini`, junto al ejecutable. Al actualizar se conserva.

## Cómo funciona

- En los discos NTFS lee la tabla de archivos (`FSCTL_ENUM_USN_DATA`), como hace Everything, en lugar de recorrer carpetas. Indexa medio millón de entradas en menos de 2 segundos.
- Sigue los cambios en vivo con el diario USN (`FSCTL_READ_USN_JOURNAL`), así que el índice siempre está al día sin volver a escanear.
- En el resto de discos recorre las carpetas una vez y después Windows le avisa de cada cambio (`ReadDirectoryChangesW`). Hace lo mismo en NTFS si no tiene permisos de administrador.
- Un disco conectado con Lince abierto entra solo en el índice a los pocos segundos. Al expulsarlo, Lince lo suelta para que Windows no diga que está en uso.
- Guarda el índice de forma compacta:
  - un arreglo por campo (padre, posición del nombre, longitud y tipo);
  - un único bloque de nombres en UTF-8, donde los repetidos (`index.js`, `desktop.ini`, `LICENSE`…) se guardan una sola vez;
  - sin tamaños ni fechas.
- No indexa carpetas que nadie busca (WinSxS, cachés de navegadores, temporales, papelera...). Así ahorra memoria y quita ruido de los resultados.
- El índice vive en un archivo temporal mapeado en memoria, junto al ejecutable. No cuenta como memoria reservada y Windows puede soltar esas páginas cuando quiera. Se borra solo al cerrar Lince.
- Lo pesado del shell de Windows (iconos, lista de aplicaciones, abrir como administrador) lo hace un ayudante: el mismo `lince.exe` en otro proceso, que solo existe mientras se usa la barra. Al cerrarse se lleva la memoria que el shell nunca devuelve.
- Las bibliotecas pesadas de Windows (`shell32`, `ole32`, `shcore`) solo se cargan en el proceso y el momento en que hacen falta.
- El panel de configuración se dibuja en la misma ventana, sin imágenes ni bibliotecas gráficas: cerrado no ocupa nada.
- A los 5 segundos de cerrarse la barra (15 si sigue a la vista sin usarse) cierra el ayudante y devuelve la memoria a Windows.
- Junta los cambios de disco de cada segundo, para no despertar al procesador con cada archivo.
- Si a Windows le falta memoria, usa primero la de Lince: su prioridad de memoria es la más baja.
- La lista de ajustes y la calculadora están dentro del ejecutable: no ocupan memoria mientras no se usan.

Proyecto independiente: no usa código de Everything ni tiene relación con voidtools. Solo sigue el mismo principio (leer la MFT y el diario USN), que está documentado por Microsoft.

## Memoria (medida en el mismo PC, Windows 11 26300)

| | Lince 1.1 | Lince 1.0 | Everything 1.4.1.1032 |
|---|---|---|---|
| Discos indexados | C:, D: y J: (538 000 entradas) | Los mismos | Solo D: (63 000). En C: falla: `failed to read NTFS boot sector: 50` |
| Memoria privada en uso, en reposo | **0,1 MB** | 0,1 MB | 7,1 MB |
| Memoria reservada (commit), en reposo | **2,7 MB** | 26,8 MB | 10,2 MB |
| Tamaño del índice | 20 MB, en archivo temporal | Parecido, en memoria reservada | — |
| Tiempo de indexado | 2,0 s | 1,8 s (dos discos) | — |
| Tiempo por búsqueda | 4-25 ms | 5-30 ms | — |

La memoria privada en uso es la que enseña el Administrador de tareas. Con el PC en marcha sube hasta cerca de 1 MB mientras Lince apunta los cambios de los discos, y vuelve a bajar.

Mientras se busca, Lince usa unos 2 MB privados y el ayudante unos 4 MB. Además, Windows carga hasta 30 MB por proceso entre páginas del índice y bibliotecas del sistema, que se sueltan en el reposo. El archivo temporal del índice ocupa unos 42 MB de disco.

Everything lee el sector de arranque del disco en bruto, y en esta versión de Windows eso falla en C:. Lince usa la vía de `DeviceIoControl`, que sí funciona. La cifra de Everything es con un solo disco.

## Instalar

Requisitos: Windows 10 u 11 y permisos de administrador, que hacen falta para leer la tabla de archivos de los discos NTFS.

**Desde la release:**

1. Descarga `lince.exe` e `instalar.ps1` de la última release y ponlos en la misma carpeta.
2. Abre PowerShell como administrador en esa carpeta y ejecuta:
   ```
   powershell -ExecutionPolicy Bypass -File instalar.ps1
   ```

**Compilando:** `cargo build --release` (con `stable-x86_64-pc-windows-gnu` o MSVC) y después el mismo `instalar.ps1`.

**Actualizar** es lo mismo: ejecuta el `instalar.ps1` de la versión nueva. La configuración se conserva.

El instalador copia `lince.exe` a `Archivos de programa\Lince` y crea la tarea programada `\Lince\Lince`. Esa tarea lo abre al iniciar sesión, con privilegios elevados.

Para quitarlo: `desinstalar.ps1`, también como administrador.

Aunque Lince corre como administrador, todo lo que abre se lanza a través del Explorador, así que los programas se abren con permisos normales. La excepción es el atajo «Abrir como administrador», que lo hace a propósito.

## Icono

`recursos/lince.ico` se incluye solo al compilar con la cadena gnu. Para cambiarlo, edita `recursos/icono.py` y ejecútalo (necesita Python y Pillow).

## Pruebas

```
cargo test --release
```

Para medir el indexado en otro PC (como administrador):

```
lince.exe --stats informe.txt
```

## Límites

- No indexa unidades de red ni DVD.
- Un disco que no es NTFS tarda más en leerse la primera vez, porque hay que recorrer sus carpetas.
- Está probado en Windows 11, con un solo monitor y discos NTFS, exFAT y FAT32. Windows 10, varios monitores y ReFS están previstos en el código, pero sin probar.
- Busca por nombre, no por contenido.
- No ordena por tamaño ni por fecha, porque no guarda esos datos.
- Con Alt+Espacio como atajo, el menú de sistema de las ventanas y otros lanzadores que usen esa combinación dejan de recibirla.
