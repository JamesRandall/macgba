@ Glide: one background that can be turned and stretched, turned and
@ stretched differently on every line, so that it's the ground. The rest is
@ an ordinary background for the clouds, another for the words, and two
@ sprites that lean: the glider, and its shadow.
@
@ Left and right turn, up and down climb and dive, A is faster, B slower.
@ Leave it alone, and it flies itself.

        .header "GLIDE", "MGLE"
        .include "lib/start.s"
        .include "lib/sound.s"

        .equ    HORIZON, 60             @ the first line of ground
        .equ    GROUND, 160 - HORIZON
        .equ    REACH,  7               @ how wide it sees: 1 << 7 dots away, it's as big as it is

        .section .bss
        .align  2
lines:  .space  160 * 16                @ for each line: how the ground's turned and stretched, and where it starts
where_x: .space 4                       @ where it is, in dots and 256ths
where_y: .space 4
angle:  .space  4                       @ 65536 to a circle
turning: .space 4                       @ how hard it's turning, which is how far it leans
speed:  .space  4
height: .space  4                       @ in 16ths of a dot
time:   .space  4
flown:  .space  4                       @ whether anybody's flying it
leans:  .space  16                      @ for the BIOS: how big, how big, and what angle

        .section .iwram
        .arm
@ Works out every line. r0 which way, as 256 to a circle; r1 how high.
make_lines:
        stmfd   sp!, {r4-r11, lr}
        ldr     r2, =sines
        and     r3, r0, #255
        mov     r3, r3, lsl #1
        ldrsh   r4, [r2, r3]            @ the sine
        add     r0, r0, #64
        and     r3, r0, #255
        mov     r3, r3, lsl #1
        ldrsh   r5, [r2, r3]            @ and the cosine
        ldr     r6, =where_x
        ldmia   r6, {r6, r7}
        ldr     r8, =lines + (HORIZON - 1) * 16
        ldr     r9, =farness
        mov     r10, #GROUND
        mov     r12, #120
1:      ldr     r2, [r9], #4            @ how big a dot of the picture is, on the ground
        mul     r3, r2, r1
        mov     r2, r3, lsr #12
        mul     r3, r2, r5
        mov     r3, r3, asr #8          @ one dot across is this far, and this
        mul     r11, r2, r4
        mov     r11, r11, asr #8
        strh    r3, [r8], #2
        mov     lr, #0
        strh    lr, [r8], #2
        strh    r11, [r8], #2
        strh    lr, [r8], #2
        @ From the glider, forwards to the line, and then half the picture to the left.
        mov     r2, r2, lsl #REACH
        mul     lr, r2, r4
        add     lr, r6, lr, asr #8
        mul     r0, r3, r12
        sub     lr, lr, r0
        str     lr, [r8], #4
        mul     lr, r2, r5
        sub     lr, r7, lr, asr #8
        mul     r0, r11, r12
        sub     lr, lr, r0
        str     lr, [r8], #4
        subs    r10, r10, #1
        bne     1b
        ldmfd   sp!, {r4-r11, lr}
        bx      lr
        .pool

        .text
        .thumb
        .thumb_func
main:   push    {lr}
        ldr     r1, =REG_DISPCNT
        mov     r0, #0x80
        strh    r0, [r1]
        ldr     r0, =palette
        ldr     r1, =PALETTE
        ldr     r2, =palette_end - palette
        bl      copy
        ldr     r0, =glider_colours
        ldr     r1, =PALETTE + 0x200
        mov     r2, #64
        bl      copy
        ldr     r0, =font
        ldr     r1, =VRAM + 0x4000
        ldr     r2, =font_end - font
        bl      copy
        ldr     r0, =glider
        ldr     r1, =SPRITES
        ldr     r2, =glider_end - glider
        bl      copy

        ldr     r0, =title
        ldr     r1, =VRAM + 0x7000 + (2 * 32 + 12) * 2
        mov     r2, #0
        bl      print
        ldr     r0, =words
        ldr     r1, =VRAM + 0x7000 + (4 * 32 + 2) * 2
        mov     r2, #0
        bl      print

        ldr     r1, =REG_BG0CNT
        ldr     r0, =14 << 8 | 1 << 2
        strh    r0, [r1]
        @ The world takes a second to make: there are the words to look at.
        ldr     r1, =REG_DISPCNT
        ldr     r0, =0x0141
        strh    r0, [r1]
        bl      make_tiles
        bl      make_world
        bl      make_clouds

        ldr     r1, =REG_BG0CNT
        ldr     r0, =15 << 8 | 3 << 2 | 3
        strh    r0, [r1, #2]
        ldr     r0, =3 << 14 | 1 << 13 | 16 << 8 | 2
        strh    r0, [r1, #4]            @ the ground: 1024 dots each way, and round again
        ldr     r1, =REG_WIN0H
        mov     r0, #240
        strh    r0, [r1]
        ldr     r0, =HORIZON << 8 | 160
        strh    r0, [r1, #4]
        ldr     r0, =0x35               @ below the horizon there's ground, and above it clouds
        strh    r0, [r1, #8]
        ldr     r0, =0x33
        strh    r0, [r1, #10]
        ldr     r1, =REG_BLDCNT
        ldr     r0, =0x0484             @ the ground's paler further away; and shows through the shadow
        strh    r0, [r1]
        ldr     r0, =0x0A00
        strh    r0, [r1, #2]

        ldr     r0, =where_x
        ldr     r1, =400 << 8
        str     r1, [r0]
        str     r1, [r0, #4]
        ldr     r0, =speed
        ldr     r1, =300
        str     r1, [r0]
        ldr     r0, =height
        ldr     r1, =560
        str     r1, [r0]

        bl      no_sprites
        bl      start_sound
        ldr     r1, =REG_DISPCNT
        ldr     r0, =0x3741
        strh    r0, [r1]

again:  bl      next_frame
        @ Three things change on every line: the ground, the colour of the sky, and how pale it is.
        ldr     r1, =REG_DMA0SAD
        ldr     r0, =lines
        ldr     r2, =REG_BG2PA
        ldr     r3, =0xA6600004
        bl      each_line
        ldr     r1, =REG_DMA2SAD
        ldr     r0, =sky + 2
        ldr     r2, =PALETTE
        ldr     r3, =0xA2400001
        bl      each_line
        ldr     r1, =REG_DMA3SAD
        ldr     r0, =mist + 2
        ldr     r2, =REG_BLDY
        ldr     r3, =0xA2400001
        bl      each_line
        ldr     r0, =sky
        ldrh    r0, [r0]
        ldr     r1, =PALETTE
        strh    r0, [r1]

        ldr     r0, =time
        ldr     r5, [r0]
        add     r5, #1
        str     r5, [r0]
        ldr     r4, =keys
        ldrh    r4, [r4]
        ldr     r0, =flown
        ldr     r1, [r0]
        cmp     r4, #0
        beq     1f
        mov     r1, #1
        str     r1, [r0]
        ldr     r0, =VRAM + 0x7000      @ (somebody knows what to do)
        ldr     r1, =0x200
        bl      clear
        b       steer
1:      cmp     r1, #0
        bne     steer
        @ By itself: round one way, then the other, up and down.
        lsr     r0, r5, #1
        bl      sine
        cmp     r0, #90
        ble     2f
        mov     r4, #KEY_LEFT
2:      cmp     r0, #0
        bgt     3f
        mov     r4, #KEY_RIGHT
3:      lsr     r0, r5, #2
        bl      sine
        mov     r1, #KEY_UP
        cmp     r0, #0
        bgt     4f
        mov     r1, #KEY_DOWN
4:      orr     r4, r1

steer:  @ It goes on leaning for a while, and gets back by itself.
        ldr     r6, =turning
        ldr     r0, [r6]
        asr     r1, r0, #4
        sub     r0, r0, r1
        mov     r1, #KEY_LEFT
        tst     r4, r1
        beq     1f
        sub     r0, #36
1:      mov     r1, #KEY_RIGHT
        tst     r4, r1
        beq     2f
        add     r0, #36
2:      str     r0, [r6]
        ldr     r1, =angle
        ldr     r7, [r1]
        asr     r2, r0, #1
        add     r7, r7, r2
        str     r7, [r1]
        lsr     r7, r7, #8

        ldr     r6, =speed
        ldr     r0, [r6]
        mov     r1, #KEY_A
        tst     r4, r1
        beq     3f
        add     r0, #8
3:      mov     r1, #KEY_B
        tst     r4, r1
        beq     4f
        sub     r0, #8
4:      ldr     r1, =900
        cmp     r0, r1
        ble     5f
        mov     r0, r1
5:      cmp     r0, #120
        bge     6f
        mov     r0, #120
6:      str     r0, [r6]

        ldr     r6, =height
        ldr     r1, [r6]
        mov     r2, #KEY_UP
        tst     r4, r2
        beq     7f
        add     r1, #10
7:      mov     r2, #KEY_DOWN
        tst     r4, r2
        beq     8f
        sub     r1, #10
8:      ldr     r2, =1000
        cmp     r1, r2
        ble     9f
        mov     r1, r2
9:      ldr     r2, =300
        cmp     r1, r2
        bge     1f
        mov     r1, r2
1:      str     r1, [r6]

        @ Forwards.
        ldr     r6, =where_x
        mov     r0, r7
        bl      sine
        ldr     r1, =speed
        ldr     r1, [r1]
        mul     r0, r1
        asr     r0, r0, #8
        ldr     r1, [r6]
        add     r1, r1, r0
        str     r1, [r6]
        mov     r0, r7
        bl      cosine
        ldr     r1, =speed
        ldr     r1, [r1]
        mul     r0, r1
        asr     r0, r0, #8
        ldr     r1, [r6, #4]
        sub     r1, r1, r0
        str     r1, [r6, #4]

        mov     r0, r7
        ldr     r1, =height
        ldr     r1, [r1]
        ldr     r3, =make_lines
        bl      call_r3
        ldr     r1, =REG_BG1HOFS        @ and the clouds go round
        lsl     r0, r7, #1
        strh    r0, [r1]

        @ The glider leans the way it's going, and so does its shadow, half as tall.
        ldr     r0, =leans
        ldr     r1, =turning
        ldr     r1, [r1]
        lsl     r1, r1, #4
        neg     r1, r1
        ldr     r2, =256
        strh    r2, [r0]
        strh    r2, [r0, #2]
        strh    r1, [r0, #4]
        ldr     r2, =340
        strh    r2, [r0, #8]
        ldr     r2, =800
        strh    r2, [r0, #10]
        asr     r1, r1, #1
        strh    r1, [r0, #12]
        ldr     r1, =shadow + 6
        mov     r2, #2
        mov     r3, #8
        swi     0x0F

        ldr     r6, =shadow
        mov     r0, r5                  @ it's never quite still
        lsl     r0, r0, #1
        bl      sine
        asr     r0, r0, #7
        add     r0, #28
        ldr     r1, =0x0300
        orr     r0, r1
        strh    r0, [r6]
        ldr     r0, =3 << 14 | 56
        strh    r0, [r6, #2]
        mov     r0, #1
        lsl     r0, r0, #10
        strh    r0, [r6, #4]
        ldr     r0, =height
        ldr     r0, [r0]
        lsr     r0, r0, #5
        add     r0, #46
        ldr     r1, =0x0700
        orr     r0, r1
        strh    r0, [r6, #8]
        ldr     r0, =3 << 14 | 1 << 9 | 56
        strh    r0, [r6, #10]
        ldr     r0, =1 << 12 | 1 << 10
        strh    r0, [r6, #12]
        b       again
        .pool

@ Has DMA do something at the end of every line: r1 its registers, r0 from, r2 to, r3 how.
each_line:
        push    {r4}
        mov     r4, #0
        str     r4, [r1, #8]
        str     r0, [r1]
        str     r2, [r1, #4]
        str     r3, [r1, #8]
        pop     {r4}
        bx      lr

@ The ground's tiles: 64 heights in 17 colours, one speckled into the next, three times over for the light.
make_tiles:
        push    {r4-r7, lr}
        ldr     r6, =VRAM
        mov     r4, #0                  @ which tile
1:      mov     r5, #0                  @ which dot
2:      mov     r7, #0
3:      ldr     r0, =speckle            @ two dots to a write: there's no writing bytes there
        lsr     r1, r5, #3
        mov     r2, #3
        and     r1, r2
        lsl     r1, r1, #2
        and     r2, r5
        add     r1, r1, r2
        ldrb    r0, [r0, r1]
        mov     r1, #63
        and     r1, r4
        lsr     r2, r1, #2
        lsl     r3, r1, #30
        lsr     r3, r3, #28
        cmp     r3, r0
        bls     4f
        add     r2, #1
4:      lsr     r0, r4, #6
        lsl     r0, r0, #5
        add     r2, r2, r0
        add     r2, #32
        lsr     r7, r7, #8
        lsl     r2, r2, #8
        orr     r7, r2
        add     r5, #1
        lsr     r0, r5, #1
        bcs     3b
        strh    r7, [r6]
        add     r6, #2
        cmp     r5, #64
        bne     2b
        add     r4, #1
        cmp     r4, #192
        bne     1b
        pop     {r4-r7, pc}

@ How high the ground is, at r0 and r1: some waves, that join up at the edges.
high:   push    {r4-r7, lr}
        mov     r4, r0
        mov     r5, r1
        lsl     r0, r5, #2
        bl      sine
        asr     r0, r0, #3
        lsl     r1, r4, #1
        add     r0, r0, r1
        bl      sine
        mov     r6, r0
        lsl     r0, r4, #2
        bl      sine
        asr     r0, r0, #2
        lsl     r1, r5, #1
        add     r0, r0, r1
        add     r0, #40
        bl      sine
        add     r6, r6, r0
        lsl     r0, r4, #2
        add     r0, r0, r4
        add     r0, r0, r4
        lsl     r1, r5, #2
        add     r0, r0, r1
        bl      sine
        asr     r0, r0, #1
        add     r6, r6, r0
        lsl     r0, r5, #3
        sub     r0, r0, r5
        sub     r0, r0, r5
        lsl     r1, r4, #2
        sub     r0, r0, r1
        bl      sine
        asr     r0, r0, #1
        add     r6, r6, r0
        lsl     r0, r4, #4
        add     r0, #90
        bl      sine
        asr     r7, r0, #3
        lsl     r0, r5, #4
        lsl     r1, r4, #3
        add     r0, r0, r1
        bl      sine
        asr     r0, r0, #3
        add     r0, r0, r7
        add     r0, r0, r6
        pop     {r4-r7, pc}
        .pool

@ The world, 128 tiles by 128: how high each is, and whether it faces the light.
make_world:
        push    {r4-r7, lr}
        ldr     r6, =VRAM + 0x8000
        mov     r5, #0
1:      mov     r4, #0
2:      mov     r7, #0
3:      mov     r0, r4
        mov     r1, r5
        bl      high
        push    {r0}
        mov     r0, r4
        sub     r0, #1
        mov     r1, r5
        sub     r1, #1
        bl      high
        pop     {r1}
        sub     r0, r1, r0              @ (more than nothing, and it's going up, away from the light)
        ldr     r2, =620
        add     r1, r1, r2
        bpl     4f
        mov     r1, #0
4:      mov     r2, #51
        mul     r1, r2
        asr     r1, r1, #10
        cmp     r1, #63
        ble     5f
        mov     r1, #63
5:      cmp     r1, #28                 @ water's flat
        blt     6f
        cmp     r0, #44
        ble     7f
        add     r1, #64
        b       6f
7:      mov     r2, #44
        neg     r2, r2
        cmp     r0, r2
        bge     6f
        add     r1, #128
6:      lsr     r7, r7, #8
        lsl     r1, r1, #8
        orr     r7, r1
        add     r4, #1
        lsr     r0, r4, #1
        bcs     3b
        strh    r7, [r6]
        add     r6, #2
        cmp     r4, #128
        bne     2b
        add     r5, #1
        cmp     r5, #128
        bne     1b
        pop     {r4-r7, pc}
        .pool

@ The clouds: zigzags on a wave, with their edges rounded off.
make_clouds:
        push    {r4-r7, lr}
        ldr     r0, =VRAM + 0x7800 + 64 * 4
        ldr     r2, =0x1000
        ldr     r3, =128
1:      strh    r2, [r0]
        add     r0, #2
        add     r2, #1
        sub     r3, #1
        bne     1b
        mov     r6, #0
2:      mov     r0, #31                 @ zigzags
        and     r0, r6
        sub     r0, #16
        bpl     3f
        neg     r0, r0
3:      mov     r4, r0
        lsl     r0, r6, #29
        lsr     r0, r0, #29
        sub     r0, #4
        bpl     4f
        neg     r0, r0
4:      lsr     r0, r0, #1
        add     r4, r4, r0
        lsr     r4, r4, #1
        lsl     r0, r6, #1
        bl      sine
        asr     r0, r0, #6
        add     r4, r4, r0
        add     r4, #8
        mov     r5, r4
5:      sub     r2, r5, r4
        lsr     r2, r2, #2
        add     r2, #1
        cmp     r2, #6
        bls     6f
        mov     r2, #6
6:      mov     r0, r6
        mov     r1, r5
        ldr     r3, =VRAM + 0xC000
        bl      plot
        add     r5, #1
        cmp     r5, #32
        bne     5b
        add     r6, #1
        lsr     r0, r6, #8
        beq     2b
        pop     {r4-r7, pc}
        .pool

title:  .asciz  "GLIDE"
words:  .asciz  "TURN, CLIMB, A AND B: FLY"
speckle: .byte  0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5
        .align
farness: .tabw  GROUND, 0x100000 / (i + 4)
sky:    .tabh   162, (6 + i * 22 / 162) | (14 + i * 17 / 162) << 5 | (27 + i * 4 / 162) << 10
mist:   .tabh   162, (i - HORIZON >= 0) * (i - HORIZON < 24) * (12 - (i - HORIZON) / 2)
        .align
palette: .rgb   0x3870D8, 0xFFFFFF, 0x284070, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xFFFFFF, 0xD0E0F8, 0xB0C8EC, 0x98B4E0, 0x88A8D8, 0xA0BCE4, 0, 0, 0, 0, 0, 0, 0, 0, 0
@ Deep water to snow: as it is, in the light, and out of it.
        .rgb    0x102870, 0x143480, 0x184090, 0x1C4CA0, 0x2058B0, 0x3880C4, 0x50A8D8, 0xF0E0A8, 0x98C858, 0x70B04C, 0x489840, 0x3A8440, 0x2C7040, 0x786850, 0x8C7C6C, 0xA09088, 0xFFFFFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0x102870, 0x143480, 0x184090, 0x1C4CA0, 0x2058B0, 0x3880C4, 0x50A8D8, 0xFFFFCD, 0xB9F46B, 0x89D75D, 0x58B94E, 0x47A14E, 0x36894E, 0x927F62, 0xAB9784, 0xC3B0A6, 0xFFFFFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0x102870, 0x143480, 0x184090, 0x1C4CA0, 0x2058B0, 0x3880C4, 0x50A8D8, 0xB2A67C, 0x709441, 0x538238, 0x35702F, 0x2B622F, 0x21532F, 0x594D3B, 0x685C50, 0x766B65, 0xBDBDBD, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
palette_end:
glider_colours:
        .rgb    0, 0x301838, 0xE07028, 0xF89038, 0xD8D8E8, 0xF8F8FF, 0x9898B0, 0xC02848, 0x40B8E8, 0x802040, 0, 0, 0, 0, 0, 0
        .rgb    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .include "lib/glider.s"
