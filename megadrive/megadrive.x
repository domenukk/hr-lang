MEMORY
{
    ROM (rx) : ORIGIN = 0, LENGTH = 0x400000
    RAM (rwx) : ORIGIN = 0xFF0000, LENGTH = 0x10000
}

ENTRY(_start)

SECTIONS
{
    _stack_top = 0x1000000;
    _stack_bottom = _stack_top - 0x4000;  /* 16KB stack for deep call chains */

    .text : SUBALIGN(4)
    {
        . = ALIGN(4);
        *(.text .text.*);
        . = ALIGN(4);
    } > ROM

    .rodata : SUBALIGN(4)
    {
        . = ALIGN(4);
        *(.rodata .rodata.*);
        . = ALIGN(4);
    } > ROM

    .data : AT(ADDR(.rodata) + SIZEOF(.rodata)) SUBALIGN(4)
    {
        . = ALIGN(4);
        _data_start = .;
        *(.data .data.*);
        _data_end = .;
    } > RAM

    .bss (NOLOAD) : SUBALIGN(4)
    {
        . = ALIGN(4);
        _bss_start = .;
        *(.bss .bss.*);
        . = ALIGN(4);
        _bss_end = .;
    } > RAM

    _data_src = LOADADDR(.data);

    _heap_start = ALIGN(4);
    _heap_end   = _stack_bottom;
}
