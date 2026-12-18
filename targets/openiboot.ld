/*
 * openiboot.ld — bare-metal linker script.
 *
 * Mirrors the original `env.Append(CPPFLAGS=['-Ttext=0x0'])` layout: the
 * exception vectors sit at 0x0 and text, rodata, data and bss follow
 * contiguously. OpenIBootEnd marks the start of the zero-filled region
 * (zeroed by ArmReset up to _end), and __heap_start anchors the global
 * allocator implemented in src/heap.rs.
 */

ENTRY(_start)

SECTIONS
{
    . = 0x0;

    .text : {
        KEEP(*(.vectors))
        *(.text .text.*)
    }

    . = ALIGN(4);
    .rodata : {
        *(.rodata .rodata.*)
    }

    . = ALIGN(4);
    .data : {
        *(.data .data.*)
        *(.sdata .sdata.*)
        *(.got)
        *(.got.plt)
    }

    . = ALIGN(4);
    .bss : {
        OpenIBootEnd = .;
        *(.bss .bss.*)
        *(.sbss .sbss.*)
        *(COMMON)
        . = ALIGN(8);
        _end = .;
    }

    . = ALIGN(64);
    __heap_start = .;

    /DISCARD/ : {
        *(.ARM.exidx*)
        *(.ARM.attributes)
        *(.comment)
        *(.note .note.*)
    }
}
