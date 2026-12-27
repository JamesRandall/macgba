@ Hello: a bit of everything the picture can do at once.
@
@ Four backgrounds that move at their own speeds, one of them clouds you can
@ see through; a sky that's a different colour on every line; water that's
@ the same picture pushed about; and sixteen marbles, some of them glass.
@ Nothing's drawn by hand but the letters: it's all worked out as it starts.

        .header "HELLO", "MHLE"
        .include "lib/start.s"
        .include "lib/sound.s"

        .equ    SHORE,  120             @ the line the water starts on

        .section .bss
        .align  2
time:   .space  4
floats: .space  320                     @ how far across each line of the water is

        .text
        .thumb
        .thumb_func
main:   push    {lr}
        ldr     r1, =REG_DISPCNT
        mov     r0, #0x80               @ (blank, while it's got ready)
        strh    r0, [r1]
        ldr     r0, =palette
        ldr     r1, =PALETTE
        ldr     r2, =palette_end - palette
        bl      copy
        ldr     r0, =marble_colours
        ldr     r1, =PALETTE + 0x200
        mov     r2, #64
        bl      copy
        ldr     r0, =font
        ldr     r1, =VRAM
        ldr     r2, =font_end - font
        bl      copy

        bl      make_far
        bl      make_near
        bl      make_clouds
        bl      make_marble

        @ The words, a letter to a place.
        ldr     r0, =title
        ldr     r1, =VRAM + 0x1800 + (4 * 32 + 6) * 2
        mov     r2, #0
        bl      print
        ldr     r0, =words
        ldr     r1, =VRAM + 0x1800 + (6 * 32 + 2) * 2
        ldr     r2, =0x1000
        bl      print
        ldr     r0, =more
        ldr     r1, =VRAM + 0x1800 + (18 * 32 + 3) * 2
        ldr     r2, =0x1000
        bl      print

        ldr     r1, =REG_BG0CNT
        ldr     r0, =3 << 8 | 0         @ words: map at $1800, letters from the start
        strh    r0, [r1]
        ldr     r0, =4 << 8 | 1 << 2 | 1
        strh    r0, [r1, #2]
        ldr     r0, =5 << 8 | 2 << 2 | 2
        strh    r0, [r1, #4]
        ldr     r0, =6 << 8 | 3 << 2 | 3
        strh    r0, [r1, #6]
        @ The clouds and the glass let through what's behind them.
        ldr     r1, =REG_BLDCNT
        ldr     r0, =0x2E48
        strh    r0, [r1]
        ldr     r0, =0x080B
        strh    r0, [r1, #2]

        bl      no_sprites
        bl      start_sound
        ldr     r1, =REG_DISPCNT
        ldr     r0, =0x1F40
        strh    r0, [r1]

again:  bl      next_frame
        @ These go again every frame: a colour, and a place across, for each line.
        ldr     r1, =REG_DMA3SAD         @ (the only one that can reach the cartridge)
        mov     r0, #0
        str     r0, [r1, #8]
        ldr     r0, =sky + 2
        str     r0, [r1]
        ldr     r0, =PALETTE
        str     r0, [r1, #4]
        ldr     r0, =0xA2400001
        str     r0, [r1, #8]
        ldr     r1, =REG_DMA0SAD
        mov     r0, #0
        str     r0, [r1, #8]
        ldr     r0, =floats + 2
        str     r0, [r1]
        ldr     r0, =REG_BG1HOFS
        str     r0, [r1, #4]
        ldr     r0, =0xA2400001
        str     r0, [r1, #8]
        ldr     r1, =PALETTE
        ldr     r0, =sky
        ldrh    r0, [r0]
        strh    r0, [r1]

        ldr     r4, =time
        ldr     r0, [r4]
        add     r0, #1
        str     r0, [r4]
        mov     r5, r0
        ldr     r1, =REG_BG0HOFS
        lsr     r2, r5, #2
        strh    r2, [r1, #8]            @ 2, a long way off
        lsr     r2, r5, #3
        strh    r2, [r1, #12]           @ 3, the clouds

        @ Where 1 is: along with everything, except that the water swings.
        ldr     r6, =floats
        mov     r7, #0
1:      mov     r0, r7
        sub     r0, #SHORE
        bmi     2f
        lsl     r0, r0, #3
        lsl     r1, r5, #2
        add     r0, r0, r1
        bl      sine
        mov     r1, r7
        sub     r1, #SHORE - 6
        mul     r0, r1
        asr     r0, r0, #10
        b       3f
2:      mov     r0, #0
3:      lsr     r1, r5, #1
        add     r0, r0, r1
        strh    r0, [r6]
        add     r6, #2
        add     r7, #1
        cmp     r7, #160
        bne     1b

        @ The marbles go round in a line, on two waves at once.
        ldr     r6, =shadow
        mov     r7, #0
4:      lsl     r0, r7, #4
        add     r0, r0, r5
        bl      sine
        mov     r1, #44
        mul     r0, r1
        asr     r0, r0, #8
        add     r0, #70
        mov     r4, #1
        and     r4, r7
        lsl     r4, r4, #10             @ (every other one's glass)
        lsl     r0, r0, #24
        lsr     r0, r0, #24
        orr     r0, r4
        strh    r0, [r6]
        lsl     r0, r7, #3
        lsl     r1, r5, #1
        sub     r0, r1, r0
        bl      cosine
        mov     r1, #104
        mul     r0, r1
        asr     r0, r0, #8
        add     r0, #112
        lsl     r0, r0, #23
        lsr     r0, r0, #23
        mov     r1, #1
        lsl     r1, r1, #14
        orr     r0, r1
        strh    r0, [r6, #2]
        mov     r0, #1
        and     r0, r7
        lsl     r0, r0, #12
        mov     r1, #1
        lsl     r1, r1, #10
        orr     r0, r1
        strh    r0, [r6, #4]
        add     r6, #8
        add     r7, #1
        cmp     r7, #16
        bne     4b
        b       again
        .pool

@ Points a map at r0 to 256 tiles one after another, 32 to a row, from row r1. r2's what's added.
lay:    lsl     r1, r1, #6
        add     r0, r0, r1
        ldr     r3, =256
1:      strh    r2, [r0]
        add     r0, #2
        add     r2, #1
        sub     r3, #1
        bne     1b
        bx      lr

@ The hills a long way off: three waves together, 256 across so they join up.
make_far:
        push    {r4-r7, lr}
        ldr     r0, =VRAM + 0x2800
        mov     r1, #9
        ldr     r2, =0x3000
        bl      lay
        mov     r6, #0
1:      lsl     r0, r6, #1
        bl      sine
        mov     r4, r0
        lsl     r0, r6, #2
        add     r0, r0, r6
        add     r0, #40
        bl      sine
        asr     r0, r0, #1
        add     r4, r4, r0
        lsl     r0, r6, #3
        sub     r0, r0, r6
        lsl     r0, r0, #1
        bl      sine
        asr     r0, r0, #3
        add     r4, r4, r0
        asr     r4, r4, #5
        add     r4, #14                 @ how far down it starts
        mov     r5, r4
        bpl     2f
        mov     r5, #0
2:      sub     r2, r5, r4              @ lighter at the top
        lsr     r2, r2, #3
        add     r2, #1
        cmp     r2, #7
        bls     3f
        mov     r2, #7
3:      mov     r0, r6
        mov     r1, r5
        ldr     r3, =VRAM + 0x8000
        bl      plot
        add     r5, #1
        cmp     r5, #64
        bne     2b
        add     r6, #1
        lsr     r0, r6, #8
        beq     1b
        pop     {r4-r7, pc}
        .pool

@ The ones close by, with grass on; and the water under them.
make_near:
        push    {r4-r7, lr}
        ldr     r0, =VRAM + 0x2000
        mov     r1, #12
        ldr     r2, =0x2000
        bl      lay
        mov     r6, #0
1:      lsl     r0, r6, #1
        add     r0, r0, r6
        bl      cosine
        mov     r4, r0
        lsl     r0, r6, #2
        bl      sine
        asr     r0, r0, #1
        add     r4, r4, r0
        asr     r4, r4, #5
        add     r4, #14
        bl      random                  @ (grass isn't cut)
        lsl     r0, r0, #31
        lsr     r0, r0, #31
        sub     r4, r4, r0
        mov     r5, r4
2:      cmp     r5, #SHORE - 96
        bge     water
        sub     r2, r5, r4
        lsr     r2, r2, #1
        add     r2, #1
        cmp     r2, #5
        bls     4f
        mov     r2, #5
        b       4f
water:  sub     r5, #SHORE - 96
        lsr     r2, r5, #3
        add     r2, #8
        mov     r7, r2
        bl      random                  @ with light on it here and there
        lsl     r0, r0, #27
        lsr     r0, r0, #27
        add     r5, #SHORE - 96
        mov     r2, r7
        cmp     r0, #0
        bne     4f
        mov     r2, #14
4:      mov     r0, r6
        mov     r1, r5
        ldr     r3, =VRAM + 0x4000
        bl      plot
        add     r5, #1
        cmp     r5, #64
        bne     2b
        add     r6, #1
        lsr     r0, r6, #8
        beq     1b
        pop     {r4-r7, pc}
        .pool

@ Clouds, out of circles.
make_clouds:
        push    {r4-r7, lr}
        ldr     r0, =VRAM + 0x3000
        mov     r1, #0
        ldr     r2, =0x4000
        bl      lay
        ldr     r7, =puffs
1:      ldrb    r6, [r7, #2]            @ how big
        cmp     r6, #0
        beq     5f
        neg     r5, r6
2:      neg     r4, r6
3:      mov     r0, r4
        mul     r0, r0
        mov     r1, r5
        mul     r1, r1
        add     r0, r0, r1
        mov     r1, r6
        mul     r1, r1
        cmp     r0, r1
        bge     4f
        mov     r2, #1                  @ darker underneath
        ldrb    r1, [r7, #1]
        add     r1, r1, r5
        cmp     r1, #40
        blt     6f
        mov     r2, #2
6:      ldrb    r0, [r7]
        add     r0, r0, r4
        lsl     r0, r0, #24
        lsr     r0, r0, #24
        ldr     r3, =VRAM + 0xC000
        bl      plot
4:      add     r4, #1
        cmp     r4, r6
        ble     3b
        add     r5, #1
        cmp     r5, r6
        ble     2b
        add     r7, #3
        b       1b
5:      pop     {r4-r7, pc}
        .pool

@ A marble, 16 dots across, lit from the left: how light it is goes by how far each dot is from there.
make_marble:
        push    {r4-r7, lr}
        ldr     r7, =SPRITES
        mov     r5, #0                  @ (four tiles in a row, each eight by eight)
1:      mov     r4, #0
2:      lsr     r0, r5, #3
        lsl     r0, r0, #1
        lsr     r1, r4, #3
        add     r0, r0, r1
        lsl     r6, r0, #5
        add     r6, r6, r7
        mov     r0, r4                  @ inside the circle?
        sub     r0, #8
        mul     r0, r0
        mov     r1, r5
        sub     r1, #8
        mul     r1, r1
        add     r0, r0, r1
        mov     r2, #0
        cmp     r0, #56
        bgt     3f
        mov     r0, r4
        sub     r0, #5
        mul     r0, r0
        mov     r1, r5
        sub     r1, #4
        mul     r1, r1
        add     r0, r0, r1
        lsr     r0, r0, #4
        add     r0, #1
        mov     r2, r0
3:      mov     r3, #7
        mov     r0, r4
        and     r0, r3
        lsl     r0, r0, #2
        lsl     r2, r0
        and     r3, r5
        lsl     r3, r3, #2
        ldr     r0, [r6, r3]
        orr     r0, r2
        str     r0, [r6, r3]
        add     r4, #1
        cmp     r4, #16
        bne     2b
        add     r5, #1
        cmp     r5, #16
        bne     1b
        pop     {r4-r7, pc}
        .pool

title:  .asciz  "HELLO FROM MACGBA"
words:  .asciz  "FOUR LAYERS, SIXTEEN BALLS"
more:   .asciz  "AND A TUNE TO GO WITH IT"
@ Where each is, and how big
puffs:  .byte   30, 34, 10, 44, 28, 14, 60, 34, 11, 72, 38, 7, 20, 38, 6
        .byte   130, 18, 7, 140, 14, 9, 152, 18, 7
        .byte   190, 44, 9, 204, 38, 13, 220, 42, 11, 232, 47, 6, 180, 47, 5
        .byte   100, 50, 5, 108, 47, 7, 116, 50, 5, 0, 0, 0
        .align
palette: .rgb   0, 0xFFFFFF, 0x3A2A6A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xFFE08A, 0x4A3A7A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xB8E05A, 0x7CC24A, 0x56A646, 0x3C8A46, 0x2A6E44, 0, 0, 0x4C8CD0, 0x3C78C0, 0x3068B0, 0x2858A0, 0x204A90, 0x183C80, 0xC8E8FF, 0
        .rgb    0, 0xC0B0E8, 0xA898DC, 0x9084D0, 0x7C74C4, 0x6C68B8, 0x605EAC, 0x5656A0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xFFFFFF, 0xE8D8F8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
palette_end:
marble_colours:
        .rgb    0, 0xFFFFFF, 0xFFD0D8, 0xFF90A8, 0xF86088, 0xD84078, 0xB02868, 0x881858, 0x681050, 0x500840, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xFFFFFF, 0xE0F8FF, 0xA8E8FF, 0x70D0F8, 0x48B0E8, 0x3090D0, 0x2070B0, 0x185898, 0x104080, 0, 0, 0, 0, 0, 0
@ From a deep blue to nearly pink, where the hills are.
sky:    .tabh   162, (4 + i * 24 / 162) | (7 + i * 17 / 162) << 5 | (19 + i * 9 / 162) << 10
        .align
