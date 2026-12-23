# Lince guide

[← Back to the main page](../README.md#english) · [Leer en español](guia.es.md)

- [Searching](#searching)
- [Keys and mouse](#keys-and-mouse)
- [Settings](#settings)
- [How it works](#how-it-works)
- [Memory and speed](#memory-and-speed)
- [Installation in detail](#installation-in-detail)
- [Building](#building)
- [Limits](#limits)

## Searching

Press **Win+S**, or open the Start menu and start typing.

| Type | To find |
|---|---|
| `report 2026` | Names with both words, in any order |
| `*.pdf` | Every file with that extension |
| `projects\ invoice` | "invoice", only inside paths that contain "projects" |
| `vsc` | Apps by their initials: Visual Studio Code |
| `musica` | "Música" too: accents and capitals do not matter |
| `wifi` | Windows settings and tools |
| `(1.5+1)x2` | The result; Enter copies it |

Each result has its own icon, the same one File Explorer shows. The label on the right says what it is: App, Program, Folder, PDF file, Settings and so on.

## Keys and mouse

| Action | Key |
|---|---|
| Show or hide the bar | **Win+S** |
| Move through the results | Tab and Shift+Tab, ↑ ↓, Page Up, Page Down or the wheel |
| Open | Enter, **Ctrl+Space** or click |
| Open result 1 to 9 directly | Ctrl+1 … Ctrl+9 |
| Open the folder it is in | **Ctrl+Enter**, Shift+Enter or right-click |
| Run as administrator | **Ctrl+Shift+Enter** |
| Copy the path, or the result of a calculation | **Ctrl+C** |
| Settings | **Ctrl+,** or the gear |
| Close | Esc, the X or the shortcut that opens it |

You can change the shortcuts in bold.

- **When you open something**, the bar tells you, waits a moment and fades out. Touch it in the meantime and it stays.
- **When you click anywhere else** on the screen, it closes.
- **When you point at a result**, buttons appear to open its folder, copy its path or run it as administrator.
- **To move the bar**, drag it by the magnifying glass or by the footer. It remembers its place.
- **To resize it**, drag the sides (width) or the top or bottom edge (rows).

## Settings

Open them with the gear, with <kbd>Ctrl</kbd> + <kbd>,</kbd> or by searching for "lince". Every change applies at once. The keyboard works too: ↑ ↓ to move, ← → to change a value, Enter to press and Esc to go back.

### Shortcuts

There are three presets, designed to keep your fingers close together:

| | Classic | Left hand | Home row |
|---|---|---|---|
| Show the bar | Win+S | Alt+Space | Alt+Space |
| Open | Ctrl+Space | Ctrl+Space | Ctrl+J |
| Open its folder | Ctrl+Enter | Ctrl+D | Ctrl+K |
| Run as administrator | Ctrl+Shift+Enter | Ctrl+E | Ctrl+L |
| Copy the path | Ctrl+C | Ctrl+C | Ctrl+C |
| Settings | Ctrl+, | Ctrl+G | Ctrl+, |

*Left hand* leaves your right hand on the mouse. *Home row* puts open, folder and administrator on J, K and L.

To change one shortcut, click its row and press the new keys. Lince tells you if they are already taken, and refuses the ones that would break other programs, such as Ctrl+C to show the bar or Alt+F4.

### Appearance

- A miniature screen shows where the bar will be. Drag it to the place you want.
- Sliders for the width, the number of visible results and the text size.
- Position (bottom, center, top or free) and dark or light theme.

### Behavior

- **When something opens, the bar…** fades out (the default), closes at once or stays.
- **Close when clicking outside**, **search from the Start menu** and **always on top** are on by default. You can turn them off.
- **Language:** automatic (Spanish if Windows is in Spanish, English in any other case), Spanish or English. It changes at once.

### Drives

Choose which ones to search. The index of a drive that is turned off takes no space.

Settings are saved in `lince.ini`, next to the executable.

## How it works

**The index**

- On NTFS drives it reads the file table (`FSCTL_ENUM_USN_DATA`) instead of walking through folders, and follows changes with the USN journal (`FSCTL_READ_USN_JOURNAL`).
- On other drives it walks through the folders once, and then Windows reports each change (`ReadDirectoryChangesW`). It does the same on NTFS when it has no administrator rights.
- A drive connected while Lince is running joins the index within a few seconds. When you eject it, Lince lets go of it so that Windows does not say it is in use.
- It stores only the name, folder and type of each file. Repeated names (`index.js`, `desktop.ini`…) are stored once.
- It skips folders nobody searches: WinSxS, browser caches, temporary files, the recycle bin…

**Memory**

- The index lives in a memory-mapped temporary file next to the executable. It does not count as reserved memory, and Windows can drop it whenever it needs to. It is deleted when Lince closes.
- Icons, the app list and running as administrator are handled by a helper: the same `lince.exe` in a second process that exists only while you use the bar. When it closes, it takes with it the memory that those parts of Windows never give back.
- Five seconds after the bar closes (15 if it stays visible but unused), Lince closes the helper and returns its memory to Windows.
- The settings panel is drawn in the same window, with no images or graphics libraries, so it takes nothing while closed.
- If Windows runs short of memory, it takes Lince's first: Lince has the lowest memory priority.

**Security**

- Lince runs as administrator to read the file table, but it opens things through File Explorer, so programs start with normal permissions. The only exception is "Run as administrator", which does it on purpose.
- It has no network code: it does not connect to anything.

This is an independent project. It does not use code from Everything and is not affiliated with voidtools. It follows the same idea of reading the file table and the USN journal, which Microsoft documents.

## Memory and speed

Measured on one PC with Windows 11 (26300):

| | Lince 1.1 | Lince 1.0 | Everything 1.4.1.1032 |
|---|---|---|---|
| Drives indexed | Three (538,000 entries) | The same | One (63,000 entries)¹ |
| Private memory in use, idle | **0.1 MB** | 0.1 MB | 7.1 MB |
| Reserved memory, idle | **2.7 MB** | 26.8 MB | 10.2 MB |
| Time to index | 2.0 s | 1.8 s (two drives) | Not measured |
| Time per search | 4-25 ms | 5-30 ms | Not measured |

¹ On that PC, Everything could not read the Windows drive (`failed to read NTFS boot sector: 50`), so its figure covers fewer files.

- Private memory in use is what Task Manager shows. On a busy PC it rises to about 1 MB while Lince records drive changes, then drops again.
- While you search, Lince uses about 2 MB of private memory and the helper about 4 MB. Windows also loads up to 30 MB per process of index pages and system libraries, which are released when idle.
- The temporary index file takes about 42 MB of disk space.

To measure it on your PC, run this as administrator in the folder where `lince.exe` is:

```powershell
.\lince.exe --stats report.txt
```

## Installation in detail

`LinceSetup.exe` is a single file and does not download anything. When you press the button, it asks Windows for administrator permission and then:

- copies the program to `Program Files\Lince`;
- creates the scheduled task `\Lince\Lince`, which starts it when you sign in, with administrator rights;
- adds Lince to Installed apps in Windows Settings, so that you can remove it from there.

The installer starts in the language of Windows. If you choose the other one at the top, Lince will use it too. Updating keeps your settings (`lince.ini`).

Uninstalling closes Lince and deletes the program, its settings, the task and the entry in Installed apps. One last file, which is still in use at that moment, is deleted by Windows the next time you restart.

## Building

You need [Rust](https://rustup.rs) with the `stable-x86_64-pc-windows-gnu` toolchain. The only dependency is `windows-sys`.

```powershell
cargo build --release
cargo test --release
```

To install the version you have just built, open its installer:

```powershell
.\target\release\lince.exe --instalar
```

`LinceSetup.exe` is that same `lince.exe` with another name: when its name contains "setup", it opens as the installer.

With MSVC, the icon is not included in the executable. To change the icon, edit `recursos/icono.py` and run it; it needs Python and Pillow.

Code comments are in Spanish.

## Limits

- It searches names, not contents.
- It cannot sort by size or date, because it does not store them.
- It does not index network drives or DVDs.
- A drive that is not NTFS takes longer to read the first time, because its folders have to be walked.
- It has been tested on Windows 11 with one monitor and NTFS, exFAT and FAT32 drives. The code allows for Windows 10, several monitors and ReFS, but they have not been tested.
- With Alt+Space as a shortcut, window system menus and other launchers that use that combination stop receiving it.
- The interface is only in English and Spanish.
