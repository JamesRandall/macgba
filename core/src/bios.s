@ The console's BIOS, as MacGba has it: written from scratch from what's
@ publicly known about what each call takes and gives back. None of it's
@ Nintendo's. It runs like any other program, so calls take time, and can be
@ interrupted, stepped through and saved half way.

        .equ    IO,     0x04000000
        .equ    HALTCNT, 0x301
        .equ    IRQ_SP, 0x03007FA0
        .equ    SVC_SP, 0x03007FE0
        .equ    SYS_SP, 0x03007F00

        .arm
        b       reset
        b       stuck                   @ an instruction there isn't
        b       swi_entry
        b       stuck
        b       stuck
        b       stuck
        b       irq_entry
        b       stuck

@ Nothing sensible can be done about these.
stuck:  b       stuck

reset:  mov     r0, #0
        mov     r1, #IO
        strb    r0, [r1, #0x208]        @ no interrupts
        mov     r0, #1
        strb    r0, [r1, #0x300]
        b       soft_reset

@ Everything a call leaves on the bus on its way out can be read by programs,
@ and some look: so where these are matters.
        .org    0x128
irq_entry:
        stmfd   sp!, {r0-r3, r12, lr}
        mov     r0, #IO
        adr     lr, irq_done
        ldr     pc, [r0, #-4]           @ the program's own
irq_done:
        ldmfd   sp!, {r0-r3, r12, lr}
        subs    pc, lr, #4

swi_entry:
        stmfd   sp!, {r11, r12, lr}
        ldrb    r12, [lr, #-2]          @ which it is: the same place in ARM and Thumb
        adr     r11, table
        ldr     r12, [r11, r12, lsl #2]
        mrs     r11, spsr
        stmfd   sp!, {r11}
        and     r11, r11, #0x80         @ interrupts only if there were
        orr     r11, r11, #0x1F
        msr     cpsr_fc, r11
        stmfd   sp!, {r2, lr}
        adr     lr, swi_done
        bx      r12
swi_done:
        ldmfd   sp!, {r2, lr}
        mov     r12, #0xD3
        msr     cpsr_fc, r12
        ldmfd   sp!, {r11}
        msr     spsr_fc, r11
        ldmfd   sp!, {r11, r12, lr}
        movs    pc, lr

        .org    0x190
        mov     r2, #4                  @ (only ever read)

table:  .word   soft_reset, ram_reset, halt, stop, intr_wait, vblank_wait, div, div_arm
        .word   sqrt, arctan, arctan2, cpu_set, cpu_fast_set, checksum, bg_affine, obj_affine
        .word   bit_unpack, lz_wram, lz_vram, huffman, rl_wram, rl_vram, diff8_wram, diff8_vram
        .word   diff16, sound_bias, driver_init, driver_mode, driver_main, driver_vsync, driver_clear, midi_freq
        .word   nothing, nothing, nothing, nothing, nothing, multiboot, reset, custom_halt
        .word   driver_off, driver_on, jump_list
        .rept   256 - 43
        .word   nothing
        .endr

multiboot:
        mov     r0, #1                  @ nobody's there
nothing:
        bx      lr
jump_list:
        mov     r1, #36
1:      subs    r1, r1, #1
        ldr     r3, =nothing
        str     r3, [r0, r1, lsl #2]
        bne     1b
        bx      lr

@ Resetting -----------------------------------------------------------------

soft_reset:
        mov     r1, #IO
        strb    r1, [r1, #0x208]
        ldrb    r4, [r1, #-6]           @ the cartridge, or memory
        ldr     r2, =0x03007E00
        mov     r0, #0
        mov     r3, #0x200
1:      subs    r3, r3, #4
        str     r0, [r2, r3]
        bgt     1b
        mov     r0, #0xD3
        msr     cpsr_fc, r0
        ldr     sp, =SVC_SP
        mov     lr, #0
        msr     spsr_fc, lr
        mov     r0, #0xD2
        msr     cpsr_fc, r0
        ldr     sp, =IRQ_SP
        mov     lr, #0
        msr     spsr_fc, lr
        mov     r0, #0x5F
        msr     cpsr_fc, r0
        ldr     sp, =SYS_SP
        cmp     r4, #0
        moveq   lr, #0x08000000
        movne   lr, #0x02000000
        adr     r0, zeros
        ldmia   r0, {r0-r12}
        bx      lr
zeros:  .space  13 * 4

@ r0: a bit for each thing to be cleared
ram_reset:
        stmfd   sp!, {r4-r6, lr}
        mov     r4, r0
        mov     r5, #IO
        mov     r0, #0x80
        strh    r0, [r5]
        tst     r4, #0x80
        beq     1f
        add     r0, r5, #0x200
        mov     r1, #0x10
        bl      clear
        add     r0, r5, #0x04
        mov     r1, #0x1C
        bl      clear
        add     r0, r5, #0x20
        mov     r1, #0x40
        bl      clear
        add     r0, r5, #0xB0
        mov     r1, #0x30
        bl      clear
        add     r0, r5, #0x100
        mov     r1, #0x10
        bl      clear
        mov     r0, #0x100
        strh    r0, [r5, #0x20]
        strh    r0, [r5, #0x26]
        strh    r0, [r5, #0x30]
        strh    r0, [r5, #0x36]
1:      tst     r4, #0x20
        beq     1f
        add     r0, r5, #0x110
        mov     r1, #0x20
        bl      clear
        mov     r0, #0x8000
        add     r1, r5, #0x130
        strh    r0, [r1, #4]
        mov     r0, #7
        strh    r0, [r1, #0x10]
1:      tst     r4, #0x40
        beq     1f
        mov     r0, #0
        strb    r0, [r5, #0x84]
        mov     r0, #0x80
        strb    r0, [r5, #0x84]
        mov     r0, #0
        str     r0, [r5, #0x80]
        strh    r0, [r5, #0x70]
        add     r0, r5, #0x90
        mov     r1, #0x10
        bl      clear
        mov     r0, #0x40
        strb    r0, [r5, #0x70]
        add     r0, r5, #0x90
        mov     r1, #0x10
        bl      clear
        mov     r0, #0
        strb    r0, [r5, #0x84]
        add     r1, r5, #0x88
        mov     r0, #0x200
        strh    r0, [r1]
1:      tst     r4, #0x01
        movne   r0, #0x02000000
        movne   r1, #0x40000
        blne    clear
        tst     r4, #0x08
        movne   r0, #0x06000000
        movne   r1, #0x18000
        blne    clear
        tst     r4, #0x10
        movne   r0, #0x07000000
        movne   r1, #0x400
        blne    clear
        tst     r4, #0x04
        movne   r0, #0x05000000
        movne   r1, #0x400
        blne    clear
        tst     r4, #0x02
        movne   r0, #0x03000000
        ldrne   r1, =0x7E00             @ (not the stacks)
        blne    clear
        ldmfd   sp!, {r4-r6, lr}
        bx      lr

@ r1 bytes at r0
clear:  mov     r2, #0
1:      stmia   r0!, {r2}
        subs    r1, r1, #4
        bgt     1b
        bx      lr

@ Waiting -------------------------------------------------------------------

halt:   mov     r2, #0
        b       custom_halt
stop:   mov     r2, #0x80
custom_halt:
        mov     r12, #IO
        strb    r2, [r12, #HALTCNT]
        bx      lr

vblank_wait:
        mov     r0, #1
        mov     r1, #1
intr_wait:
        stmfd   sp!, {r4, lr}
        mov     r3, #0
        mov     r4, #1
        mov     r12, #IO
        cmp     r0, #0
        blne    happened                @ those that have been don't count
1:      strb    r3, [r12, #HALTCNT]
        bl      happened
        beq     1b
        ldmfd   sp!, {r4, lr}
        bx      lr
@ Whether any of r1 have happened, going by what the program's handler says.
happened:
        strb    r3, [r12, #0x208]
        ldrh    r2, [r12, #-8]
        ands    r0, r1, r2
        eorne   r2, r2, r0
        strneh  r2, [r12, #-8]
        strb    r4, [r12, #0x208]
        bx      lr

@ Sums ----------------------------------------------------------------------

div_arm:
        mov     r3, r0
        mov     r0, r1
        mov     r1, r3
@ r0 / r1: gives r0, what's left in r1, and r3 without its sign
@ (By nothing it goes on for ever, as the real one does.)
div:    ands    r3, r1, #0x80000000     @ (this goes out of the top of the answer)
        rsbmi   r1, r1, #0
        eors    r12, r3, r0, asr #32    @ top bit: the answer's sign; carry: the rest's
        rsbcs   r0, r0, #0
        mov     r2, r1
1:      cmp     r2, r0, lsr #1
        movls   r2, r2, lsl #1
        bcc     1b
2:      cmp     r0, r2
        adc     r3, r3, r3
        subcs   r0, r0, r2
        teq     r2, r1
        movne   r2, r2, lsr #1
        bne     2b
        mov     r1, r0
        mov     r0, r3
        movs    r12, r12, lsl #1
        rsbcs   r0, r0, #0
        rsbmi   r1, r1, #0
        bx      lr
@ A guess, made better until it stops getting smaller: half of it, and half of dividing by it
sqrt:   stmfd   sp!, {r4}
        mov     r12, r0
        mov     r1, #1
1:      cmp     r0, r1
        movhi   r0, r0, lsr #1
        movhi   r1, r1, lsl #1
        bhi     1b
2:      mov     r0, r12
        mov     r4, r1
        mov     r3, #0
        mov     r2, r1
3:      cmp     r2, r0, lsr #1
        movls   r2, r2, lsl #1
        bcc     3b
4:      cmp     r0, r2
        adc     r3, r3, r3
        subcs   r0, r0, r2
        teq     r2, r1
        movne   r2, r2, lsr #1
        bne     4b
        add     r1, r1, r3
        mov     r1, r1, lsr #1
        cmp     r1, r4
        bcc     2b
        mov     r0, r4
        ldmfd   sp!, {r4}
        bx      lr

@ r0, from -1 to 1 in 14 bits: a series
arctan: mul     r1, r0, r0
        mov     r1, r1, asr #14
        rsb     r1, r1, #0
        mov     r3, #0xA9
        mul     r3, r1, r3
        mov     r3, r3, asr #14
        add     r3, r3, #0x390
        .irp    k, 0x91C, 0xFB6, 0x16AA, 0x2081, 0x3651, 0xA2F9
        mul     r3, r1, r3
        mov     r3, r3, asr #14
        add     r3, r3, #\k & 0xFF00
        add     r3, r3, #\k & 0xFF
        .endr
        mul     r0, r3, r0
        mov     r0, r0, asr #16
        bx      lr

@ The angle to x, y: 65536 all the way round
arctan2:
        stmfd   sp!, {r4-r7, lr}
        cmp     r1, #0
        bne     1f
        cmp     r0, #0
        movge   r0, #0
        movlt   r0, #0x8000
        b       5f
1:      cmp     r0, #0
        bne     1f
        cmp     r1, #0
        movge   r0, #0x4000
        movlt   r0, #0xC000
        b       5f
1:      mov     r4, r0
        mov     r5, r1
        movs    r6, r0
        rsbmi   r6, r6, #0              @ how far across, and how far up
        movs    r7, r1
        rsbmi   r7, r7, #0
        cmp     r6, r7
        bcc     2f
        bne     3f
        @ (Just between the two, one's as good as the other: but which it is shows.)
        eors    r0, r4, r5
        bpl     1f
        cmp     r4, #0
        b       3f
1:      cmp     r4, #0
        bmi     2f
3:      mov     r0, r5, lsl #14
        mov     r1, r4
        bl      div
        bl      arctan
        cmp     r4, #0
        addlt   r0, r0, #0x8000
        b       5f
2:      mov     r0, r4, lsl #14
        mov     r1, r5
        bl      div
        bl      arctan
        cmp     r5, #0
        rsbge   r0, r0, #0x4000
        rsblt   r0, r0, #0xC000
5:      mov     r0, r0, lsl #16
        mov     r0, r0, lsr #16
        mov     r3, #0x170
        ldmfd   sp!, {r4-r7, lr}
        bx      lr

checksum:
        ldr     r0, =0xBAAE187F         @ what an ordinary console says
        bx      lr

@ Copying -------------------------------------------------------------------

@ Whether r12 bytes at r0 are anywhere but in here: eq if they're not, and nobody's to see them
allowed:
        tst     r0, #0x0E000000
        bxeq    lr
        add     r12, r0, r12
        tst     r12, #0x0E000000
        bx      lr

@ r0 to r1. r2: how many, bit 24 for the same one over and over, bit 26 for words
cpu_set:
        stmfd   sp!, {r4, r5, lr}
        mov     r4, r2, lsl #11
        movs    r12, r4, lsr #9
        beq     9f
        bl      allowed
        beq     9f
        tst     r2, #0x04000000
        beq     3f
        add     r5, r1, r4, lsr #9
        tst     r2, #0x01000000
        beq     2f
        cmp     r1, r5
        bge     9f
        ldr     r3, [r0]
1:      cmp     r1, r5
        stmltia r1!, {r3}
        blt     1b
        b       9f
2:      cmp     r1, r5
        ldmltia r0!, {r3}
        stmltia r1!, {r3}
        blt     2b
        b       9f
3:      mov     r4, r4, lsr #10
        .rept   7                       @ (the real one's slower to start)
        nop
        .endr
        mov     r5, #0
        tst     r2, #0x01000000
        beq     2f
        cmp     r4, #0
        beq     9f
        ldrh    r3, [r0]
1:      cmp     r5, r4
        strlth  r3, [r1, r5]
        addlt   r5, r5, #2
        blt     1b
        b       9f
2:      cmp     r5, r4
        ldrlth  r3, [r0, r5]
        strlth  r3, [r1, r5]
        addlt   r5, r5, #2
        blt     2b
9:      ldmfd   sp!, {r4, r5, lr}
        bx      lr

@ The same, eight words at a time
cpu_fast_set:
        stmfd   sp!, {r4-r10, lr}
        nop                             @ (which is as long as the real one takes)
        mov     r10, r2, lsl #11
        movs    r12, r10, lsr #9
        beq     9f
        bl      allowed
        beq     9f
        add     r10, r1, r10, lsr #9
        tst     r2, #0x01000000
        beq     2f
        ldr     r2, [r0]
        mov     r3, r2
        mov     r4, r2
        mov     r5, r2
        mov     r6, r2
        mov     r7, r2
        mov     r8, r2
        mov     r9, r2
1:      cmp     r1, r10
        stmltia r1!, {r2-r9}
        blt     1b
        b       9f
2:      cmp     r1, r10
        ldmltia r0!, {r2-r9}
        stmltia r1!, {r2-r9}
        blt     2b
9:      ldmfd   sp!, {r4-r10, lr}
        bx      lr

@ Turning -------------------------------------------------------------------

@ The sine and cosine of the angle in r3 (its top eight bits): in r11 and r12
wave:   mov     r3, r3, lsr #8
        ldr     r12, =sines
        mov     r11, r3, lsl #1
        ldrsh   r11, [r12, r11]
        add     r3, r3, #64
        and     r3, r3, #255
        mov     r3, r3, lsl #1
        ldrsh   r12, [r12, r3]
        bx      lr

@ r2 of them, from r0 to r1: the middle in the picture and on the screen, how big, and how far round
bg_affine:
        stmfd   sp!, {r4-r11, lr}
1:      subs    r2, r2, #1
        blt     9f
        ldrh    r3, [r0, #16]
        bl      wave
        ldrsh   r9, [r0, #12]
        ldrsh   r10, [r0, #14]
        mul     r4, r12, r9
        mov     r4, r4, asr #14         @ PA
        mul     r5, r11, r9
        mov     r5, r5, asr #14         @ -PB
        mul     r6, r11, r10
        mov     r6, r6, asr #14         @ PC
        mul     r7, r12, r10
        mov     r7, r7, asr #14         @ PD
        ldrsh   r9, [r0, #8]
        ldrsh   r10, [r0, #10]
        ldmia   r0, {r3, r12}
        rsb     r11, r9, #0
        mla     r3, r4, r11, r3
        mla     r8, r5, r10, r3
        str     r8, [r1, #8]
        mla     r12, r6, r11, r12
        rsb     r10, r10, #0
        mla     r8, r7, r10, r12
        str     r8, [r1, #12]
        strh    r4, [r1]
        rsb     r5, r5, #0
        strh    r5, [r1, #2]
        strh    r6, [r1, #4]
        strh    r7, [r1, #6]
        add     r0, r0, #20
        add     r1, r1, #16
        b       1b
9:      ldmfd   sp!, {r4-r11, lr}
        bx      lr

@ r2 of them, from r0 to r1, each part r3 from the last: how big, and how far round
obj_affine:
        stmfd   sp!, {r4-r11, lr}
        mov     r8, r3
1:      subs    r2, r2, #1
        blt     9b
        ldrh    r3, [r0, #4]
        bl      wave
        ldrsh   r9, [r0]
        ldrsh   r10, [r0, #2]
        mul     r4, r12, r9
        mul     r5, r11, r9
        mul     r6, r11, r10
        mul     r7, r12, r10
        mov     r4, r4, asr #14
        mov     r5, r5, asr #14
        rsb     r5, r5, #0
        mov     r6, r6, asr #14
        mov     r7, r7, asr #14
        strh    r4, [r1], r8
        strh    r5, [r1], r8
        strh    r6, [r1], r8
        strh    r7, [r1], r8
        add     r0, r0, #8
        b       1b

sines:  .sine   256, 0x4000

@ Unpacking -----------------------------------------------------------------

@ r0 to r1. r2: how many bytes, how many bits each has, how many it's to have, and what's added
bit_unpack:
        stmfd   sp!, {r4-r11, lr}
        ldrh    r3, [r2]
        mov     r12, r3
        bl      allowed
        beq     9f
        ldrb    r4, [r2, #2]
        ldrb    r5, [r2, #3]
        ldr     r6, [r2, #4]
        mov     r7, r6, lsr #31         @ whether it's added to nothing too
        bic     r6, r6, #0x80000000
        mov     r8, #0                  @ the word so far, and how much of it
        mov     r9, #0
        mov     r11, #0xFF
        rsb     r10, r4, #8
        mov     r11, r11, lsr r10
1:      subs    r3, r3, #1
        blt     9f
        ldrb    r10, [r0], #1
        mov     r12, #8
2:      ands    r2, r10, r11
        cmpeq   r7, #1
        addeq   r2, r2, r6
        tst     r10, r11
        addne   r2, r2, r6
        orr     r8, r8, r2, lsl r9
        add     r9, r9, r5
        cmp     r9, #32
        strge   r8, [r1], #4
        movge   r8, #0
        movge   r9, #0
        mov     r10, r10, lsr r4
        subs    r12, r12, r4
        bgt     2b
        b       1b
9:      ldmfd   sp!, {r4-r11, lr}
        bx      lr

@ What these all begin with: r2 is how big it'll be. eq if it's nowhere to read from
header: ldr     r2, [r0], #4
        mov     r2, r2, lsr #8
        mov     r12, r2
        b       allowed

@ Writes the byte in r3, to memory that takes any
        .macro  put_byte
        strb    r3, [r1], #1
        .endm
@ The same, to memory that only takes halfwords: r9 has the one that's waiting, and r10 how far on it goes
        .macro  put_half
        orr     r9, r9, r3, lsl r10
        eors    r10, r10, #8
        streqh  r9, [r1], #2
        moveq   r9, #0
        .endm

        .macro  lz, put, half
        stmfd   sp!, {r4-r11, lr}
        bl      header
        beq     9f
        mov     r9, #0
        mov     r10, #0
1:      cmp     r2, #0
        ble     9f
        ldrb    r4, [r0], #1            @ eight of them: a byte, or some there've been
        mov     r5, #8
2:      subs    r5, r5, #1
        blt     1b
        tst     r4, #0x80
        mov     r4, r4, lsl #1
        bne     3f
        ldrb    r3, [r0], #1
        \put
        subs    r2, r2, #1
        bgt     2b
        b       9f
3:      ldrb    r6, [r0], #1
        ldrb    r7, [r0], #1
        orr     r7, r7, r6, lsl #8
        bic     r7, r7, #0xF000
        add     r7, r7, #1              @ how far back
        mov     r6, r6, lsr #4
        add     r6, r6, #3              @ and how many
4:      .if     \half
        add     r8, r1, r10, lsr #3
        sub     r8, r8, r7
        bic     r3, r8, #1
        ldrh    r3, [r3]
        tst     r8, #1
        movne   r3, r3, lsr #8
        and     r3, r3, #255
        .else
        ldrb    r3, [r1, -r7]
        .endif
        \put
        subs    r2, r2, #1
        beq     9f
        subs    r6, r6, #1
        bgt     4b
        b       2b
9:      ldmfd   sp!, {r4-r11, lr}
        bx      lr
        .endm
lz_wram:
        lz      put_byte, 0
lz_vram:
        lz      put_half, 1
        .ltorg

        .macro  rl, put
        stmfd   sp!, {r4-r11, lr}
        bl      header
        beq     9f
        mov     r9, #0
        mov     r10, #0
1:      cmp     r2, #0
        ble     9f
        ldrb    r4, [r0], #1
        ands    r5, r4, #0x80
        and     r4, r4, #0x7F
        bne     3f
        add     r4, r4, #1              @ that many different ones
2:      ldrb    r3, [r0], #1
        \put
        subs    r2, r2, #1
        beq     9f
        subs    r4, r4, #1
        bgt     2b
        b       1b
3:      add     r4, r4, #3              @ or one, that many times
        ldrb    r5, [r0], #1
4:      mov     r3, r5
        \put
        subs    r2, r2, #1
        beq     9f
        subs    r4, r4, #1
        bgt     4b
        b       1b
9:      ldmfd   sp!, {r4-r11, lr}
        bx      lr
        .endm
rl_wram:
        rl      put_byte
rl_vram:
        rl      put_half

@ A tree, then bits that say which way to go down it
huffman:
        stmfd   sp!, {r4-r11, lr}
        ldrb    r4, [r0]
        and     r4, r4, #15             @ how many bits each comes out as
        bl      header
        beq     9f
        add     r5, r0, #1              @ the top of the tree
        ldrb    r3, [r0]
        add     r3, r3, #1
        add     r0, r0, r3, lsl #1
        mov     r6, #0                  @ the word so far, and how much of it
        mov     r7, #0
        mov     r8, r5
1:      cmp     r2, #0
        ble     9f
        ldr     r9, [r0], #4
        mov     r10, #32
2:      subs    r10, r10, #1
        blt     1b
        ldrb    r3, [r8]
        and     r11, r3, #0x3F
        add     r11, r11, #1
        bic     r12, r8, #1
        add     r8, r12, r11, lsl #1
        movs    r9, r9, lsl #1
        addcs   r8, r8, #1
        movcs   r3, r3, lsl #1
        tst     r3, #0x80
        beq     2b
        ldrb    r3, [r8]                @ the end of a branch
        mov     r8, r5
        orr     r6, r6, r3, lsl r7
        add     r7, r7, r4
        cmp     r7, #32
        blt     2b
        str     r6, [r1], #4
        mov     r6, #0
        mov     r7, #0
        subs    r2, r2, #4
        bgt     2b
9:      ldmfd   sp!, {r4-r11, lr}
        bx      lr

        .macro  diff8, put
        stmfd   sp!, {r4-r11, lr}
        bl      header
        beq     9f
        mov     r9, #0
        mov     r10, #0
        mov     r4, #0
1:      subs    r2, r2, #1
        blt     9f
        ldrb    r3, [r0], #1
        add     r4, r4, r3
        and     r4, r4, #255
        mov     r3, r4
        \put
        b       1b
9:      ldmfd   sp!, {r4-r11, lr}
        bx      lr
        .endm
diff8_wram:
        diff8   put_byte
diff8_vram:
        diff8   put_half
diff16: stmfd   sp!, {r4, lr}
        bl      header
        beq     9f
        mov     r4, #0
1:      subs    r2, r2, #2
        blt     9f
        ldrh    r3, [r0], #2
        add     r4, r4, r3
        strh    r4, [r1], #2
        b       1b
9:      ldmfd   sp!, {r4, lr}
        bx      lr

@ Sound ---------------------------------------------------------------------

@ Moves the middle of the sound to nothing, or to where it should be, slowly so it isn't heard
sound_bias:
        mov     r12, #IO
        add     r12, r12, #0x88
        cmp     r0, #0
        movne   r0, #0x200
1:      ldrh    r2, [r12]
        bic     r3, r2, #0xFC00
        cmp     r3, r0
        bxeq    lr
        addlt   r2, r2, #2
        subgt   r2, r2, #2
        strh    r2, [r12]
        mov     r3, r1
2:      subs    r3, r3, #1
        bpl     2b
        b       1b

@ How fast to play the wave at r0 for the key r1, and r2 256ths of the way to the next
midi_freq:
        stmfd   sp!, {r4-r8, lr}
        ldr     r4, [r0, #4]
        mov     r5, r2, lsl #24
        cmp     r1, #178
        movgt   r1, #178
        movgt   r5, #0xFF000000
        mov     r6, r1
        bl      key
        mov     r7, r0
        add     r6, r6, #1
        bl      key
        sub     r0, r0, r7
        umull   r1, r3, r0, r5
        add     r7, r7, r3
        umull   r1, r0, r4, r7
        ldmfd   sp!, {r4-r8, lr}
        bx      lr
@ The key in r6 as a fraction of 2^32
key:    mov     r1, #14                 @ octaves down from the top
        mov     r2, r6
1:      cmp     r2, #12
        subge   r2, r2, #12
        subge   r1, r1, #1
        bge     1b
        adr     r0, notes
        ldr     r0, [r0, r2, lsl #2]
        mov     r0, r0, lsr r1
        bx      lr
@ 2^31 times each twelfth of an octave
notes:  .word   0x80000000, 0x879C7C97, 0x8FACD61E, 0x9837F051, 0xA14517CC, 0xAADC0847
        .word   0xB504F333, 0xBFC886BB, 0xCB2FF529, 0xD744FCCA, 0xE411F03A, 0xF1A1BF38

driver_init:
driver_mode:
driver_main:
driver_vsync:
driver_clear:
driver_off:
driver_on:
        bx      lr
        .ltorg
