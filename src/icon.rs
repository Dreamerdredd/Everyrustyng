//! Icono del ejecutable: la sección de recursos de Windows escrita a mano, para no depender de un
//! compilador de recursos. Va dentro del .exe y solo la lee el Explorador: en marcha no ocupa memoria.
//! shortcut: solo con la cadena gnu, que es la de la versión publicada; con MSVC haría falta probarlo.

const ICO: &[u8] = include_bytes!("../recursos/lince.ico");
const _: () = assert!(ICO[4] == 8, "la tabla de abajo cuenta con 8 tamaños");

/// Dónde empieza la imagen `i` dentro del .ico.
const fn at(i: usize) -> u32 {
    let p = 6 + 16 * i + 12;
    u32::from_le_bytes([ICO[p], ICO[p + 1], ICO[p + 2], ICO[p + 3]])
}

// Un árbol de tres niveles (tipo, número, idioma) que acaba en «dirección y tamaño».
// Tipo 3 = cada imagen; tipo 14 = el grupo que las reúne, casi igual que la cabecera del .ico.
std::arch::global_asm!(
    r#"
    .section .rsrc,"dr"
    .p2align 2
.Lrs:
    .long 0, 0, 0, 0x20000
    .long 3, 0x80000000 + .Lrs_images - .Lrs
    .long 14, 0x80000000 + .Lrs_groups - .Lrs
.Lrs_images:
    .long 0, 0, 0, 0x80000
    .irp i, 0, 1, 2, 3, 4, 5, 6, 7
    .long \i + 1, 0x80000000 + .Lrs_lang\i - .Lrs
    .endr
.Lrs_groups:
    .long 0, 0, 0, 0x10000
    .long 1, 0x80000000 + .Lrs_lang8 - .Lrs
    .irp i, 0, 1, 2, 3, 4, 5, 6, 7, 8
.Lrs_lang\i:
    .long 0, 0, 0, 0x10000
    .long 0, .Lrs_data\i - .Lrs
    .endr
    .macro lince_image i, at
.Lrs_data\i:
    .rva .Lrs_ico + \at
    .incbin "recursos/lince.ico", 6 + 16 * \i + 8, 4
    .long 0, 0
    .endm
    lince_image 0, {0}
    lince_image 1, {1}
    lince_image 2, {2}
    lince_image 3, {3}
    lince_image 4, {4}
    lince_image 5, {5}
    lince_image 6, {6}
    lince_image 7, {7}
.Lrs_data8:
    .rva .Lrs_group
    .long .Lrs_end - .Lrs_group, 0, 0
.Lrs_group:
    .incbin "recursos/lince.ico", 0, 6
    .irp i, 0, 1, 2, 3, 4, 5, 6, 7
    .incbin "recursos/lince.ico", 6 + 16 * \i, 12
    .short \i + 1
    .endr
.Lrs_end:
    .p2align 3
.Lrs_ico:
    .incbin "recursos/lince.ico"
    .text
    "#,
    const at(0), const at(1), const at(2), const at(3), const at(4), const at(5), const at(6), const at(7),
);
