# Guía de Lince

[← Volver a la portada](../README.md#español) · [Read it in English](guide.en.md)

- [Buscar](#buscar)
- [Teclas y ratón](#teclas-y-ratón)
- [Configuración](#configuración)
- [Cómo funciona](#cómo-funciona)
- [Memoria y velocidad](#memoria-y-velocidad)
- [Instalación en detalle](#instalación-en-detalle)
- [Compilar](#compilar)
- [Límites](#límites)

## Buscar

Pulsa **Win+S**, o abre el menú Inicio y empieza a escribir.

| Escribe | Encuentra |
|---|---|
| `informe 2026` | Nombres con las dos palabras, en cualquier orden |
| `*.pdf` | Todos los archivos con esa extensión |
| `proyectos\ factura` | «factura» solo dentro de rutas que contengan «proyectos» |
| `vsc` | Aplicaciones por sus siglas: Visual Studio Code |
| `musica` | También «Música»: no importan tildes ni mayúsculas |
| `wifi` | Ajustes y herramientas de Windows |
| `(1,5+1)x2` | El resultado de la cuenta; Intro lo copia |

Cada resultado lleva su propio icono, el mismo del Explorador, y a la derecha dice qué es: Aplicación, Programa, Carpeta, Archivo PDF, Configuración…

## Teclas y ratón

| Acción | Tecla |
|---|---|
| Mostrar u ocultar la barra | **Win+S** |
| Moverse por los resultados | Tab y Mayús+Tab, ↑ ↓, RePág, AvPág o la rueda |
| Abrir | Intro, **Ctrl+Espacio** o clic |
| Abrir directamente el resultado 1 a 9 | Ctrl+1 … Ctrl+9 |
| Abrir la carpeta que lo contiene | **Ctrl+Intro**, Mayús+Intro o clic derecho |
| Ejecutar como administrador | **Ctrl+Mayús+Intro** |
| Copiar la ruta, o el resultado de la cuenta | **Ctrl+C** |
| Configuración | **Ctrl+,** o el engranaje |
| Cerrar | Esc, la X o el mismo atajo que la abre |

Los atajos en negrita se pueden cambiar.

- **Al abrir algo**, la barra avisa («Abriendo…»), espera un momento y se desvanece. Si la tocas mientras tanto, se queda.
- **Al tocar cualquier otra parte** de la pantalla, se cierra.
- **Al pasar el ratón por un resultado** salen botones para abrir su carpeta, copiar la ruta o ejecutarlo como administrador.
- **Para moverla**, arrástrala desde la lupa o desde el pie. Recuerda el sitio.
- **Para cambiar su tamaño**, arrastra los lados (ancho) o el borde de arriba o de abajo (filas).

## Configuración

Se abre con el engranaje, con <kbd>Ctrl</kbd> + <kbd>,</kbd> o buscando «lince». Cada cambio se aplica al momento. También se maneja con el teclado: ↑ ↓ para moverse, ← → para cambiar, Intro para pulsar y Esc para volver.

### Atajos

Hay tres preajustes, pensados para no separar los dedos:

| | Clásico | Mano izquierda | Fila central |
|---|---|---|---|
| Mostrar la barra | Win+S | Alt+Espacio | Alt+Espacio |
| Abrir | Ctrl+Espacio | Ctrl+Espacio | Ctrl+J |
| Abrir su carpeta | Ctrl+Intro | Ctrl+D | Ctrl+K |
| Como administrador | Ctrl+Mayús+Intro | Ctrl+E | Ctrl+L |
| Copiar la ruta | Ctrl+C | Ctrl+C | Ctrl+C |
| Configuración | Ctrl+, | Ctrl+G | Ctrl+, |

*Mano izquierda* deja la derecha en el ratón. *Fila central* pone abrir, carpeta y administrador en J, K y L.

Para cambiar un atajo, pulsa su fila y después las teclas nuevas. Lince avisa si ya está en uso y no deja elegir los que estropearían otros programas, como Ctrl+C para mostrar la barra o Alt+F4.

### Aspecto

- Una pantalla en miniatura enseña cómo queda la barra. Arrástrala ahí a donde la quieras.
- Deslizadores para el ancho, los resultados a la vista y el tamaño del texto.
- Posición (abajo, centro, arriba o libre) y tema oscuro o claro.

### Comportamiento

- **Al abrir algo, la barra…** se va con suavidad (así viene), se cierra al momento o se queda.
- **Cerrar al tocar fuera**, **buscar desde el menú Inicio** y **siempre encima** vienen encendidos y se pueden apagar.
- **Idioma:** automático (español si Windows está en español, inglés en cualquier otro caso), español o inglés. Cambia al momento.

### Discos

Elige en cuáles buscar. El índice de un disco apagado no ocupa nada.

Los ajustes se guardan en `lince.ini`, junto al ejecutable.

## Cómo funciona

**El índice**

- En los discos NTFS lee la tabla de archivos (`FSCTL_ENUM_USN_DATA`) en lugar de recorrer carpetas, y sigue los cambios con el diario USN (`FSCTL_READ_USN_JOURNAL`).
- En el resto de discos recorre las carpetas una vez, y después Windows le avisa de cada cambio (`ReadDirectoryChangesW`). Hace lo mismo en NTFS si no tiene permisos de administrador.
- Un disco conectado con Lince abierto entra solo en el índice a los pocos segundos. Al expulsarlo, Lince lo suelta para que Windows no diga que está en uso.
- Guarda solo el nombre, la carpeta y el tipo de cada archivo. Los nombres repetidos (`index.js`, `desktop.ini`…) se guardan una sola vez.
- Se salta carpetas que nadie busca: WinSxS, cachés de navegadores, temporales, papelera…

**La memoria**

- El índice vive en un archivo temporal mapeado en memoria, junto al ejecutable. No cuenta como memoria reservada y Windows puede soltarlo cuando quiera. Se borra solo al cerrar Lince.
- Los iconos, la lista de aplicaciones y abrir como administrador los lleva un ayudante: el mismo `lince.exe` en otro proceso, que solo existe mientras se usa la barra. Al cerrarse se lleva la memoria que esas partes de Windows nunca devuelven.
- A los 5 segundos de cerrarse la barra (15 si sigue a la vista sin usarse), Lince cierra el ayudante y devuelve la memoria a Windows.
- El panel de configuración se dibuja en la misma ventana, sin imágenes ni bibliotecas gráficas: cerrado no ocupa nada.
- Si a Windows le falta memoria, usa primero la de Lince: su prioridad de memoria es la más baja.

**La seguridad**

- Lince corre como administrador para leer la tabla de archivos, pero abre las cosas a través del Explorador, así que los programas se abren con permisos normales. La única excepción es «Abrir como administrador», que lo hace a propósito.
- No tiene código de red: no se conecta a ninguna parte.

Es un proyecto independiente. No usa código de Everything ni tiene relación con voidtools; sigue el mismo principio de leer la tabla de archivos y el diario USN, que Microsoft documenta.

## Memoria y velocidad

Medido en un mismo PC con Windows 11 (26300):

| | Lince 1.1 | Lince 1.0 | Everything 1.4.1.1032 |
|---|---|---|---|
| Discos indexados | Tres (538 000 entradas) | Los mismos | Uno (63 000 entradas)¹ |
| Memoria privada en uso, en reposo | **0,1 MB** | 0,1 MB | 7,1 MB |
| Memoria reservada, en reposo | **2,7 MB** | 26,8 MB | 10,2 MB |
| Tiempo de indexado | 2,0 s | 1,8 s (dos discos) | No medido |
| Tiempo por búsqueda | 4-25 ms | 5-30 ms | No medido |

¹ En ese PC, Everything no pudo leer el disco de Windows (`failed to read NTFS boot sector: 50`), así que su cifra es con menos archivos.

- La memoria privada en uso es la que enseña el Administrador de tareas. Con el PC en marcha sube hasta cerca de 1 MB mientras Lince apunta los cambios de los discos, y vuelve a bajar.
- Mientras se busca, Lince usa unos 2 MB privados y el ayudante unos 4 MB. Windows carga además hasta 30 MB por proceso entre páginas del índice y bibliotecas del sistema, que se sueltan en el reposo.
- El archivo temporal del índice ocupa unos 42 MB de disco.

Para medirlo en tu PC, ejecuta esto como administrador en la carpeta de `lince.exe`:

```powershell
.\lince.exe --stats informe.txt
```

## Instalación en detalle

`LinceSetup.exe` es un solo archivo y no descarga nada. Al pulsar el botón, pide a Windows permiso de administrador y después:

- copia el programa a `Archivos de programa\Lince`;
- crea la tarea programada `\Lince\Lince`, que lo abre al iniciar sesión con permisos de administrador;
- añade Lince a las aplicaciones instaladas de Windows, para que puedas quitarlo desde ahí.

El instalador sale en el idioma de Windows. Si eliges el otro arriba, Lince también lo usará. Al actualizar se conservan tus ajustes (`lince.ini`).

Al desinstalar, se cierra Lince y se borran el programa, sus ajustes, la tarea y la ficha de aplicaciones instaladas. Queda un último archivo, que en ese momento está en uso: lo borra Windows la próxima vez que reinicies.

## Compilar

Necesitas [Rust](https://rustup.rs) con la cadena `stable-x86_64-pc-windows-gnu`. La única dependencia es `windows-sys`.

```powershell
cargo build --release
cargo test --release
```

Para instalar la versión que acabas de compilar, abre su instalador:

```powershell
.\target\release\lince.exe --instalar
```

`LinceSetup.exe` es ese mismo `lince.exe` con otro nombre: si el nombre contiene «setup», se abre como instalador.

Con MSVC el icono no se incluye en el ejecutable. Para cambiar el icono, edita `recursos/icono.py` y ejecútalo; necesita Python y Pillow.

Los comentarios del código están en español.

## Límites

- Busca por nombre, no por contenido.
- No ordena por tamaño ni por fecha, porque no guarda esos datos.
- No indexa unidades de red ni DVD.
- Un disco que no es NTFS tarda más en leerse la primera vez, porque hay que recorrer sus carpetas.
- Está probado en Windows 11, con un solo monitor y discos NTFS, exFAT y FAT32. Windows 10, varios monitores y ReFS están previstos en el código, pero sin probar.
- Con Alt+Espacio como atajo, el menú de sistema de las ventanas y otros lanzadores que usen esa combinación dejan de recibirla.
- La interfaz solo está en español e inglés.
