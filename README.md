<div align="center">

<img src="docs/img/portada.png" alt="Everyrusthing: find anything on your PC, instantly. Encuentra todo en tu PC, al instante." width="880">

**[English](#english)** &nbsp;·&nbsp; **[Español](#español)** &nbsp;·&nbsp; **[Download / Descargar](../../releases/latest)**

![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-E8842C?style=flat-square&labelColor=2B201C) ![Rust](https://img.shields.io/badge/made%20with%20%2F%20hecho%20en-Rust-E8842C?style=flat-square&labelColor=2B201C) ![740 KB](https://img.shields.io/badge/.exe-740%20KB-E8842C?style=flat-square&labelColor=2B201C) ![0.1 MB idle](https://img.shields.io/badge/RAM-0.1%20MB%20idle%20%2F%20en%20reposo-E8842C?style=flat-square&labelColor=2B201C)

</div>

---

## English

Everyrusthing is a search bar for Windows. Press **Win+S**, type a few letters and open any file, folder, app or Windows setting. It is written in Rust and uses almost no memory while it waits.

The program itself is called **Lince**, Spanish for *lynx*, an animal known for its sharp eyesight.

### What it does

- **Finds everything by name:** files and folders on any internal or USB drive, installed apps, Windows settings and classic tools such as Device Manager.
- **Answers as you type.** On the test PC, half a million files take 2 seconds to index and each search takes less than 25 milliseconds.
- **Stays out of the way.** It opens what you choose, fades out and gives its memory back to Windows.
- **Adapts to you:** change the shortcuts, size, position and theme from a visual settings panel.
- **Speaks English and Spanish.** It follows the language of Windows, and you can change it in the settings.
- **Does quick math:** type `(1.5+1)x2` and press Enter to copy the result.
- **Keeps your data on your PC.** It has no network code, no ads and no telemetry.

<table>
  <tr>
    <td width="50%"><img src="docs/img/en/atajos.png" alt="Shortcut settings with three presets"><br><sub><b>Shortcuts.</b> Three presets, or record your own keys.</sub></td>
    <td width="50%"><img src="docs/img/en/aspecto.png" alt="Appearance settings with a miniature screen"><br><sub><b>Appearance.</b> Drag the bar on the miniature screen to place it.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/img/en/comportamiento.png" alt="Behavior settings, with the language at the bottom"><br><sub><b>Behavior.</b> Choose how the bar closes, and the language.</sub></td>
    <td width="50%"><img src="docs/img/en/discos.png" alt="Drive settings"><br><sub><b>Drives.</b> Choose where to search.</sub></td>
  </tr>
</table>

### Install

<img src="docs/img/en/instalar.png" alt="Lince installer, with a language switch and an Install button" width="330" align="right">

1. Download **`LinceSetup.exe`** from the [latest release](../../releases/latest).
2. Open it and press **Install**.
3. Windows asks for permission: choose **Yes**.

Then press **Win+S**. Lince will also start with Windows from now on.

- **To update**, open the new `LinceSetup.exe`: your settings are kept.
- **To remove it**, go to Windows Settings → Apps → Installed apps → Lince → Uninstall.

<br clear="right">

> [!IMPORTANT]
> The program is not digitally signed, so Windows may say that it "protected your PC". If you trust this project, choose **More info** and then **Run anyway**. Lince needs administrator rights to read the drives' file table quickly. The apps you open from it still run with normal permissions.

### Basic keys

| Do this | Press |
|---|---|
| Show or hide the bar | <kbd>Win</kbd> + <kbd>S</kbd> |
| Move through the results | <kbd>↑</kbd> <kbd>↓</kbd> or <kbd>Tab</kbd> |
| Open | <kbd>Enter</kbd> or click |
| Open the folder it is in | <kbd>Ctrl</kbd> + <kbd>Enter</kbd> or right-click |
| Run as administrator | <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>Enter</kbd> |
| Copy the path | <kbd>Ctrl</kbd> + <kbd>C</kbd> |
| Settings | <kbd>Ctrl</kbd> + <kbd>,</kbd> or the gear |

### Good to know

- It searches names, not the text inside files.
- It does not search network drives.
- It has been tested on Windows 11 with one monitor and NTFS, exFAT and FAT32 drives. Windows 10, several monitors and ReFS should work but have not been tested.

**[Read the full guide →](docs/guide.en.md)** Search tricks, every setting, how it works, memory figures and how to build it.

---

## Español

Everyrusthing es una barra de búsqueda para Windows. Pulsa **Win+S**, escribe unas letras y abre cualquier archivo, carpeta, aplicación o ajuste de Windows. Está escrita en Rust y casi no gasta memoria mientras espera.

El programa se llama **Lince**, por la vista de lince.

### Qué hace

- **Encuentra todo por su nombre:** archivos y carpetas de cualquier disco interno o USB, aplicaciones instaladas, ajustes de Windows y herramientas clásicas como el Administrador de dispositivos.
- **Responde mientras escribes.** En el PC de pruebas, medio millón de archivos se indexan en 2 segundos y cada búsqueda tarda menos de 25 milésimas.
- **No estorba.** Abre lo que eliges, se desvanece y devuelve su memoria a Windows.
- **Se adapta a ti:** cambia los atajos, el tamaño, la posición y el tema desde un panel visual.
- **Habla español e inglés.** Usa el idioma de Windows, y puedes cambiarlo en la configuración.
- **Hace cuentas rápidas:** escribe `(1,5+1)x2` y pulsa Intro para copiar el resultado.
- **Tus datos no salen de tu PC.** No tiene código de red, ni anuncios, ni telemetría.

<table>
  <tr>
    <td width="50%"><img src="docs/img/es/atajos.png" alt="Atajos con tres preajustes"><br><sub><b>Atajos.</b> Tres preajustes, o graba tus propias teclas.</sub></td>
    <td width="50%"><img src="docs/img/es/aspecto.png" alt="Aspecto, con una pantalla en miniatura"><br><sub><b>Aspecto.</b> Arrastra la barra en la pantalla en miniatura para colocarla.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/img/es/comportamiento.png" alt="Comportamiento, con el idioma al final"><br><sub><b>Comportamiento.</b> Elige cómo se cierra la barra y el idioma.</sub></td>
    <td width="50%"><img src="docs/img/es/discos.png" alt="Discos donde buscar"><br><sub><b>Discos.</b> Elige dónde buscar.</sub></td>
  </tr>
</table>

### Instalar

<img src="docs/img/es/instalar.png" alt="Instalador de Lince, con el idioma y el botón Instalar" width="330" align="right">

1. Descarga **`LinceSetup.exe`** de la [última versión](../../releases/latest).
2. Ábrelo y pulsa **Instalar**.
3. Windows te pide permiso: elige **Sí**.

Después pulsa **Win+S**. Desde ese momento, Lince también se abrirá solo con Windows.

- **Para actualizar**, abre el `LinceSetup.exe` nuevo: tus ajustes se conservan.
- **Para quitarlo**, ve a Configuración de Windows → Aplicaciones → Aplicaciones instaladas → Lince → Desinstalar.

<br clear="right">

> [!IMPORTANT]
> El programa no está firmado, así que Windows puede decir que «protegió su PC». Si confías en este proyecto, elige **Más información** y después **Ejecutar de todas formas**. Lince pide permisos de administrador para leer rápido la tabla de archivos de los discos. Lo que abres desde él se abre con permisos normales.

### Teclas básicas

| Para | Pulsa |
|---|---|
| Mostrar u ocultar la barra | <kbd>Win</kbd> + <kbd>S</kbd> |
| Moverte por los resultados | <kbd>↑</kbd> <kbd>↓</kbd> o <kbd>Tab</kbd> |
| Abrir | <kbd>Intro</kbd> o clic |
| Abrir la carpeta donde está | <kbd>Ctrl</kbd> + <kbd>Intro</kbd> o clic derecho |
| Ejecutar como administrador | <kbd>Ctrl</kbd> + <kbd>Mayús</kbd> + <kbd>Intro</kbd> |
| Copiar la ruta | <kbd>Ctrl</kbd> + <kbd>C</kbd> |
| Configuración | <kbd>Ctrl</kbd> + <kbd>,</kbd> o el engranaje |

### Conviene saber

- Busca por nombre, no por el texto que hay dentro de los archivos.
- No busca en unidades de red.
- Está probado en Windows 11 con un monitor y discos NTFS, exFAT y FAT32. Windows 10, varios monitores y ReFS deberían funcionar, pero no se han probado.

**[Lee la guía completa →](docs/guia.es.md)** Trucos de búsqueda, todos los ajustes, cómo funciona, cifras de memoria y cómo compilarlo.
