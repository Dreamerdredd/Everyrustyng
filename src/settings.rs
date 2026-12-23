//! Páginas de Configuración y herramientas de Windows que se pueden buscar.
//! Tabla fija dentro del exe: no ocupa memoria de trabajo.

/// (nombre, palabras clave sin tildes, destino)
type Setting = (&'static str, &'static str, &'static str);

// Las rutas con C:\Windows se cambian por la carpeta real de Windows al buscar (ver ui.rs).
/// Cada página en español y en inglés: ([nombre, nombre], [claves, claves], destino).
const SETTINGS: &[([&str; 2], [&str; 2], &str)] = &[
    (["Configuración de Lince", "Lince settings"], ["ajustes lince atajos teclas barra posicion tamano tema idioma language", "options lince shortcuts keys bar position size theme language idioma"], crate::ui::OWN_SETTINGS),
    (["Wi-Fi", "Wi-Fi"], ["wifi red inalambrica internet conexion", "wifi wireless network internet connection"], "ms-settings:network-wifi"),
    (["Red e Internet", "Network & internet"], ["red internet ethernet ip conexion", "network internet ethernet ip connection"], "ms-settings:network-status"),
    (["VPN", "VPN"], ["vpn red privada", "vpn private network"], "ms-settings:network-vpn"),
    (["Proxy", "Proxy"], ["proxy red", "proxy network"], "ms-settings:network-proxy"),
    (["Bluetooth y dispositivos", "Bluetooth & devices"], ["bluetooth dispositivos auriculares emparejar", "bluetooth devices headphones pair"], "ms-settings:bluetooth"),
    (["Pantalla", "Display"], ["pantalla monitor resolucion brillo escala hdr hz", "display screen monitor resolution brightness scale hdr hz"], "ms-settings:display"),
    (["Luz nocturna", "Night light"], ["luz nocturna filtro azul noche", "night light blue filter"], "ms-settings:nightlight"),
    (["Gráficos", "Graphics"], ["graficos gpu rendimiento tarjeta grafica", "graphics gpu performance video card"], "ms-settings:display-advancedgraphics"),
    (["Sonido", "Sound"], ["sonido audio volumen altavoces microfono salida entrada", "sound audio volume speakers microphone output input"], "ms-settings:sound"),
    (["Mezclador de volumen", "Volume mixer"], ["volumen mezclador aplicaciones sonido", "volume mixer apps sound"], "ms-settings:apps-volume"),
    (["Notificaciones", "Notifications"], ["notificaciones avisos no molestar", "notifications alerts do not disturb"], "ms-settings:notifications"),
    (["Energía y batería", "Power & battery"], ["energia bateria suspension apagado ahorro", "power battery sleep shutdown saver"], "ms-settings:powersleep"),
    (["Almacenamiento", "Storage"], ["almacenamiento disco espacio liberar sensor", "storage disk drive space free up sense"], "ms-settings:storagesense"),
    (["Portapapeles", "Clipboard"], ["portapapeles historial copiar pegar", "clipboard history copy paste"], "ms-settings:clipboard"),
    (["Multitarea", "Multitasking"], ["multitarea ventanas acoplar escritorios virtuales", "multitasking windows snap virtual desktops"], "ms-settings:multitasking"),
    (["Mouse", "Mouse"], ["mouse raton puntero cursor velocidad", "mouse pointer cursor speed"], "ms-settings:mousetouchpad"),
    (["Teclado y escritura", "Keyboard & typing"], ["teclado escritura autocorreccion", "keyboard typing autocorrect"], "ms-settings:typing"),
    (["Impresoras y escáneres", "Printers & scanners"], ["impresora escaner imprimir", "printer scanner print"], "ms-settings:printers"),
    (["Aplicaciones instaladas", "Installed apps"], ["aplicaciones programas desinstalar instaladas quitar", "installed apps programs uninstall remove"], "ms-settings:appsfeatures"),
    (["Aplicaciones predeterminadas", "Default apps"], ["predeterminadas abrir con navegador por defecto", "default apps open with browser"], "ms-settings:defaultapps"),
    (["Aplicaciones de inicio", "Startup apps"], ["inicio arranque startup al iniciar", "startup apps boot autostart"], "ms-settings:startupapps"),
    (["Fondo de escritorio", "Desktop background"], ["fondo escritorio wallpaper imagen", "desktop background wallpaper picture"], "ms-settings:personalization-background"),
    (["Colores y modo oscuro", "Colors & dark mode"], ["colores modo oscuro claro acento transparencia", "colors dark light mode accent transparency"], "ms-settings:colors"),
    (["Temas", "Themes"], ["temas personalizacion iconos escritorio", "themes personalization desktop icons"], "ms-settings:themes"),
    (["Barra de tareas", "Taskbar"], ["barra tareas taskbar iconos", "taskbar icons"], "ms-settings:taskbar"),
    (["Pantalla de bloqueo", "Lock screen"], ["bloqueo pantalla lock", "lock screen"], "ms-settings:lockscreen"),
    (["Fecha y hora", "Date & time"], ["fecha hora reloj zona horaria", "date time clock time zone"], "ms-settings:dateandtime"),
    (["Idioma y región", "Language & region"], ["idioma region lenguaje formato", "language region format"], "ms-settings:regionlanguage"),
    (["Windows Update", "Windows Update"], ["actualizaciones windows update actualizar", "windows update updates upgrade"], "ms-settings:windowsupdate"),
    (["Seguridad de Windows", "Windows Security"], ["seguridad defender antivirus firewall virus", "security defender antivirus firewall virus"], "windowsdefender:"),
    (["Privacidad y seguridad", "Privacy & security"], ["privacidad permisos camara microfono ubicacion", "privacy permissions camera microphone location"], "ms-settings:privacy"),
    (["Cuentas", "Accounts"], ["cuenta usuario perfil", "account user profile"], "ms-settings:yourinfo"),
    (["Opciones de inicio de sesión", "Sign-in options"], ["inicio sesion contrasena pin huella hello", "sign in login password pin fingerprint hello"], "ms-settings:signinoptions"),
    (["Juegos y modo juego", "Gaming & Game Mode"], ["juegos modo juego game bar xbox", "games gaming mode game bar xbox"], "ms-settings:gaming-gamemode"),
    (["Accesibilidad", "Accessibility"], ["accesibilidad lupa narrador contraste tamano texto", "accessibility magnifier narrator contrast text size"], "ms-settings:easeofaccess"),
    (["Recuperación", "Recovery"], ["recuperacion restablecer formatear pc", "recovery reset format pc"], "ms-settings:recovery"),
    (["Información del sistema", "About this PC"], ["informacion sistema acerca nombre equipo version especificaciones", "about system information device name version specifications"], "ms-settings:about"),
    (["Solucionar problemas", "Troubleshoot"], ["solucionar problemas reparar", "troubleshoot problems repair fix"], "ms-settings:troubleshoot"),
    (["Panel de control", "Control Panel"], ["panel control clasico", "control panel classic"], "C:\\Windows\\System32\\control.exe"),
    (["Administrador de dispositivos", "Device Manager"], ["dispositivos drivers controladores hardware", "devices drivers hardware"], "C:\\Windows\\System32\\devmgmt.msc"),
    (["Administración de discos", "Disk Management"], ["discos particiones formatear unidad", "disks partitions format drive"], "C:\\Windows\\System32\\diskmgmt.msc"),
    (["Servicios", "Services"], ["servicios services", "services"], "C:\\Windows\\System32\\services.msc"),
    (["Variables de entorno", "Environment variables"], ["variables entorno path sistema avanzado", "environment variables path system advanced"], "C:\\Windows\\System32\\SystemPropertiesAdvanced.exe"),
    (["Conexiones de red", "Network connections"], ["adaptadores red ethernet ncpa", "adapters network ethernet ncpa"], "C:\\Windows\\System32\\ncpa.cpl"),
    (["Programas y características", "Programs and Features"], ["desinstalar programas appwiz", "uninstall programs appwiz"], "C:\\Windows\\System32\\appwiz.cpl"),
    (["Opciones de energía", "Power Options"], ["energia plan rendimiento powercfg", "power plan performance powercfg"], "C:\\Windows\\System32\\powercfg.cpl"),
];

/// La lista en el idioma elegido.
pub fn all() -> impl Iterator<Item = Setting> {
    let i = crate::lang::english() as usize;
    SETTINGS.iter().map(move |(name, keys, target)| (name[i], keys[i], *target))
}

#[cfg(test)]
mod tests {
    #[test]
    fn claves_sin_tildes() {
        for (names, keys, target) in super::SETTINGS {
            assert!(names.iter().all(|n| !n.is_empty()) && !target.is_empty());
            for k in keys {
                assert_eq!(crate::fold::fold(k), k.as_bytes(), "{k}");
            }
        }
    }
}
