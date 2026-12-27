@ Burrow: a small game. Go under the ground eating berries, each of which
@ makes you longer, and don't bump into the walls or yourself. Stars don't
@ stay long, and are worth more. START begins, and until then it plays by
@ itself; A goes faster.
@
@ The best score's kept in the cartridge, so it's there next time.

        .header "BURROW", "MBRE"
        .include "lib/start.s"
        .include "lib/sound.s"

        .equ    ACROSS, 30              @ how big the field is, walls and all, in tiles
        .equ    DOWN,   20
        .equ    TOP,    2               @ the first row of it: there are words above
        .equ    MAP,    VRAM + 0x2000   @ the ground, the words and the earth behind
        .equ    WORDS,  VRAM + 0x1800
        .equ    BACK,   VRAM + 0x2800
        .equ    SAVED,  0x0E000000

        .section .bss
        .align  2
trail:  .space  1024 * 2                @ every place it's been, the last 1024: where it is, and the way it went
field:  .space  32 * 32                 @ a byte for each tile: whether there's something in it
        .align  2
newest: .space  4                       @ how far round the trail it is
length: .space  4
growing: .space 4
heading: .space 4                       @ 0 right, 1 down, 2 left, 3 up
wanted: .space  4
moved:  .space  4                       @ dots it's gone towards the next tile, of 8
berry:  .space  4                       @ which tile
star:   .space  4                       @ which tile, and how long it'll stay
star_time: .space 4
score:  .space  4
best:   .space  4
playing: .space 4                       @ (whose go it is: 0 its own)
over:   .space  4                       @ how long since it bumped into something
puff:   .space  4                       @ where one is, and how old
puff_age: .space 4
time:   .space  4
digits: .space  12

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
        ldr     r0, =thing_colours
        ldr     r1, =PALETTE + 0x200
        mov     r2, #32
        bl      copy
        ldr     r0, =font
        ldr     r1, =VRAM
        ldr     r2, =font_end - font
        bl      copy
        ldr     r0, =ground
        ldr     r1, =VRAM + 0x4000
        ldr     r2, =ground_end - ground
        bl      copy
        @ Sprites want their tiles in the order they come: 16 across is two rows of two.
        ldr     r0, =things
        ldr     r1, =SPRITES
        ldr     r2, =things_end - things
        bl      copy
        ldr     r1, =REG_BG0CNT
        ldr     r0, =3 << 8 | 0
        strh    r0, [r1]
        ldr     r0, =4 << 8 | 1 << 2 | 1
        strh    r0, [r1, #2]
        ldr     r0, =5 << 8 | 1 << 2 | 2
        strh    r0, [r1, #4]
        ldr     r1, =REG_BG0VOFS        @ (the words sit half way down the space for them)
        ldr     r0, =508
        strh    r0, [r1]

        @ The earth, a stone here and there.
        ldr     r4, =BACK
        ldr     r5, =1024
1:      bl      random
        mov     r1, #15
        and     r0, r1
        mov     r1, #0
        cmp     r0, #3
        bhs     2f
        mov     r1, r0
2:      add     r1, #2
        ldr     r0, =0x2000
        orr     r1, r0
        strh    r1, [r4]
        add     r4, #2
        sub     r5, #1
        bne     1b

        @ The best there's been, if it was ever kept. (One byte at a time, as that memory likes it.)
        ldr     r4, =SAVED
        mov     r5, #0
        ldr     r6, =mark
3:      ldrb    r0, [r4, r5]
        ldrb    r1, [r6, r5]
        cmp     r0, r1
        bne     4f
        add     r5, #1
        cmp     r5, #4
        bne     3b
        ldrb    r0, [r4, #4]
        ldrb    r1, [r4, #5]
        lsl     r1, r1, #8
        orr     r0, r1
        ldr     r1, =best
        str     r0, [r1]
        b       5f
4:      mov     r0, #0                  @ (it's new, or was something else's)
        bl      keep_best
5:      ldr     r0, =label_score
        ldr     r1, =WORDS + 2
        mov     r2, #0
        bl      print
        ldr     r0, =label_best
        ldr     r1, =WORDS + 20 * 2
        mov     r2, #0
        bl      print

        bl      no_sprites
        bl      start_sound
        bl      new_game
        ldr     r1, =REG_DISPCNT
        ldr     r0, =0x1740
        strh    r0, [r1]

again:  bl      next_frame
        ldr     r0, =time
        ldr     r1, [r0]
        add     r1, #1
        str     r1, [r0]
        ldr     r0, =pressed
        ldrh    r0, [r0]
        mov     r1, #KEY_START
        tst     r0, r1
        beq     1f
        ldr     r0, =playing
        mov     r1, #1
        str     r1, [r0]
        bl      new_game
        b       3f
1:      ldr     r0, =over
        ldr     r1, [r0]
        cmp     r1, #0
        beq     2f
        add     r1, #1                  @ it's bumped into something: a pause, and then it plays by itself
        str     r1, [r0]
        cmp     r1, #180
        bne     3f
        ldr     r0, =playing
        mov     r1, #0
        str     r1, [r0]
        bl      new_game
        b       3f
2:      bl      steer
        bl      go_on
3:      bl      show
        b       again
        .pool

@ Everything as it is at the start.
new_game:
        push    {r4-r7, lr}
        ldr     r0, =over
        mov     r1, #0
        str     r1, [r0]
        ldr     r0, =score
        str     r1, [r0]
        ldr     r0, =moved
        str     r1, [r0]
        ldr     r0, =heading
        str     r1, [r0]
        ldr     r0, =wanted
        str     r1, [r0]
        ldr     r0, =newest
        str     r1, [r0]
        ldr     r0, =star_time
        str     r1, [r0]
        ldr     r0, =puff_age
        str     r1, [r0]
        ldr     r0, =growing
        mov     r1, #4
        str     r1, [r0]
        ldr     r0, =length
        mov     r1, #1
        str     r1, [r0]
        ldr     r0, =field
        ldr     r1, =1024
        bl      clear
        ldr     r0, =MAP
        ldr     r1, =2048
        bl      clear
        @ Walls all round, and a few posts.
        mov     r5, #TOP
1:      mov     r4, #0
2:      cmp     r4, #0
        beq     3f
        cmp     r4, #ACROSS - 1
        beq     3f
        cmp     r5, #TOP
        beq     3f
        cmp     r5, #DOWN - 1
        bne     4f
3:      mov     r1, #5
        bl      build
4:      add     r4, #1
        cmp     r4, #ACROSS
        bne     2b
        add     r5, #1
        cmp     r5, #DOWN
        bne     1b
        ldr     r6, =posts
5:      ldrb    r4, [r6]
        cmp     r4, #0
        beq     6f
        ldrb    r5, [r6, #1]
        mov     r1, #6
        bl      build
        add     r6, #2
        b       5b
6:      @ It starts in the middle.
        ldr     r0, =11 * 32 + 6
        ldr     r1, =trail
        strh    r0, [r1]
        ldr     r2, =field
        mov     r3, #1
        strb    r3, [r2, r0]
        bl      new_berry

        ldr     r0, =WORDS + (8 * 32) * 2
        mov     r1, #128
        lsl     r1, r1, #2
        bl      clear
        ldr     r0, =playing
        ldr     r0, [r0]
        cmp     r0, #0
        bne     7f
        ldr     r0, =title
        ldr     r1, =WORDS + (8 * 32 + 10) * 2
        ldr     r2, =0x1000
        bl      print
        ldr     r0, =label_start
        ldr     r1, =WORDS + (13 * 32 + 9) * 2
        mov     r2, #0
        bl      print
7:      bl      show_score
        pop     {r4-r7, pc}
        .pool

@ Puts something that can't be gone through at r4 across, r5 down: r1 is which.
build:  lsl     r2, r5, #5
        add     r2, r2, r4
        ldr     r3, =field
        mov     r0, #1
        strb    r0, [r3, r2]
        lsl     r2, r2, #1
        ldr     r3, =MAP
        mov     r0, #4
        lsl     r0, r0, #12
        orr     r1, r0
        strh    r1, [r3, r2]
        bx      lr

@ Finds somewhere with nothing in it, in r0.
empty:  push    {r4, lr}
1:      bl      random
        ldr     r1, =0x3FF
        and     r0, r1
        cmp     r0, #(TOP + 1) * 32
        blo     1b
        ldr     r1, =(DOWN - 1) * 32
        cmp     r0, r1
        bhs     1b
        mov     r1, #31
        and     r1, r0
        cmp     r1, #ACROSS - 1
        bhs     1b
        ldr     r1, =field
        ldrb    r1, [r1, r0]
        cmp     r1, #0
        bne     1b
        pop     {r4, pc}

new_berry:
        push    {lr}
        bl      empty
        ldr     r1, =berry
        str     r0, [r1]
        pop     {pc}
        .pool

@ Which way it's going next: what's held, or what it thinks best.
steer:  push    {r4-r7, lr}
        ldr     r0, =playing
        ldr     r0, [r0]
        cmp     r0, #0
        beq     think
        ldr     r0, =keys
        ldrh    r0, [r0]
        ldr     r4, =wanted
        ldr     r5, =heading
        ldr     r5, [r5]
        ldr     r6, =ways
        mov     r7, #0
1:      ldrb    r1, [r6, r7]
        tst     r0, r1
        beq     2f
        mov     r2, r7                  @ (not straight back)
        eor     r2, r5
        cmp     r2, #2
        beq     2f
        str     r7, [r4]
2:      add     r7, #1
        cmp     r7, #4
        bne     1b
        pop     {r4-r7, pc}

@ By itself: whichever way's nearest the berry, of those that it can go, and that have some room.
think:  ldr     r0, =moved
        ldr     r0, [r0]
        cmp     r0, #0
        bne     9f
        bl      where
        mov     r4, r0
        ldr     r6, =0x7FFFFFFF         @ the least there's been
        mov     r7, #0
3:      ldr     r0, =heading
        ldr     r0, [r0]
        eor     r0, r7
        cmp     r0, #2
        beq     7f
        ldr     r1, =steps_to
        lsl     r0, r7, #1
        ldrsh   r5, [r1, r0]
        add     r5, r5, r4
        ldr     r1, =field
        ldrb    r0, [r1, r5]
        cmp     r0, #0
        bne     7f
        @ How far, and more for every side of it that's shut.
        ldr     r0, =berry
        ldr     r0, [r0]
        mov     r1, #31
        mov     r2, r0
        and     r2, r1
        mov     r3, r5
        and     r3, r1
        sub     r2, r2, r3
        bpl     4f
        neg     r2, r2
4:      lsr     r0, r0, #5
        lsr     r3, r5, #5
        sub     r0, r0, r3
        bpl     5f
        neg     r0, r0
5:      add     r0, r0, r2
        lsl     r0, r0, #1
        push    {r0}
        ldr     r1, =field
        add     r1, r1, r5
        ldrb    r2, [r1, #1]
        sub     r1, #32
        ldrb    r0, [r1]
        add     r2, r2, r0
        ldrb    r0, [r1, #31]
        add     r2, r2, r0
        add     r1, #64
        ldrb    r0, [r1]
        add     r2, r2, r0
        lsl     r2, r2, #2              @ (four shut is the end of it)
        cmp     r2, #12
        blo     6f
        add     r2, #200
6:      pop     {r0}
        add     r3, r0, r2
        bl      random                  @ (and a whim, or it can go round and round for ever)
        mov     r1, #3
        and     r0, r1
        add     r0, r0, r3
        cmp     r0, r6
        bge     7f
        mov     r6, r0
        ldr     r0, =wanted
        str     r7, [r0]
7:      add     r7, #1
        cmp     r7, #4
        bne     3b
9:      pop     {r4-r7, pc}
        .pool

@ The tile it's in, in r0.
where:  ldr     r0, =newest
        ldr     r0, [r0]
        lsl     r0, r0, #1
        ldr     r1, =trail
        ldrh    r0, [r1, r0]
        bx      lr

@ On it goes: a dot or two, and into the next tile when it's gone eight.
go_on:  push    {r4-r7, lr}
        ldr     r0, =star_time
        ldr     r1, [r0]
        cmp     r1, #0
        beq     1f
        sub     r1, #1
        str     r1, [r0]
1:      ldr     r4, =moved
        ldr     r0, [r4]
        cmp     r0, #0
        bne     2f
        @ At the start of a tile it can turn; and it finds out whether it can get in the next.
        ldr     r1, =wanted
        ldr     r1, [r1]
        ldr     r2, =heading
        str     r1, [r2]
        push    {r0}
        bl      where
        ldr     r1, =heading
        ldr     r1, [r1]
        lsl     r1, r1, #1
        ldr     r2, =steps_to
        ldrsh   r1, [r2, r1]
        add     r0, r0, r1
        ldr     r1, =field
        ldrb    r1, [r1, r0]
        pop     {r0}
        cmp     r1, #0
        beq     2f
        b       bump
2:      add     r0, #1                  @ faster as it's longer, or with A
        ldr     r1, =length
        ldr     r1, [r1]
        ldr     r2, =time
        ldr     r2, [r2]
        lsl     r2, r2, #31
        beq     3f
        cmp     r1, #30
        blo     3f
        add     r0, #1
3:      ldr     r1, =keys
        ldrh    r1, [r1]
        lsr     r1, r1, #1              @ (A's the first of them)
        bcc     4f
        ldr     r1, =playing
        ldr     r1, [r1]
        cmp     r1, #0
        beq     4f
        add     r0, #1
4:      cmp     r0, #8
        bhs     5f
        str     r0, [r4]
        b       done_going

5:      sub     r0, #8
        str     r0, [r4]
        bl      where
        ldr     r1, =heading
        ldr     r1, [r1]
        lsl     r1, r1, #1
        ldr     r2, =steps_to
        ldrsh   r1, [r2, r1]
        mov     r5, r0
        add     r5, r5, r1
        @ What it was in's part of its body now; and it's in the new one.
        ldr     r1, =MAP
        lsl     r2, r0, #1
        ldr     r3, =0x3001
        strh    r3, [r1, r2]
        ldr     r1, =field
        mov     r2, #1
        strb    r2, [r1, r5]
        ldr     r1, =newest
        ldr     r2, [r1]
        add     r2, #1
        ldr     r3, =1023
        and     r2, r3
        str     r2, [r1]
        ldr     r3, =trail
        lsl     r2, r2, #1
        strh    r5, [r3, r2]
        ldr     r1, =growing
        ldr     r2, [r1]
        cmp     r2, #0
        beq     6f
        sub     r2, #1
        str     r2, [r1]
        ldr     r1, =length
        ldr     r2, [r1]
        add     r2, #1
        str     r2, [r1]
        b       7f
6:      @ The end of its tail comes out of where it was.
        mov     r0, #0
        bl      nth
        ldr     r1, =field
        mov     r2, #0
        strb    r2, [r1, r0]
        ldr     r1, =MAP
        lsl     r0, r0, #1
        strh    r2, [r1, r0]
        mov     r0, #1
        neg     r0, r0
        bl      nth
        ldr     r1, =MAP
        lsl     r0, r0, #1
        ldr     r2, =0x3007
        strh    r2, [r1, r0]
7:      ldr     r1, =berry
        ldr     r1, [r1]
        cmp     r1, r5
        bne     8f
        mov     r0, #1
        bl      eaten
        bl      new_berry
        ldr     r1, =star_time          @ now and then there's a star as well
        ldr     r2, [r1]
        cmp     r2, #0
        bne     8f
        bl      random
        lsl     r0, r0, #30
        bne     8f
        bl      empty
        ldr     r1, =star
        str     r0, [r1]
        ldr     r1, =star_time
        ldr     r2, =400
        str     r2, [r1]
8:      ldr     r1, =star_time
        ldr     r1, [r1]
        cmp     r1, #0
        beq     done_going
        ldr     r1, =star
        ldr     r1, [r1]
        cmp     r1, r5
        bne     done_going
        ldr     r1, =star_time
        mov     r2, #0
        str     r2, [r1]
        mov     r0, #5
        bl      eaten
done_going:
        pop     {r4-r7, pc}
        .pool

@ The tile that's r0 further back than the end of its tail, in r0.
nth:    ldr     r1, =length
        ldr     r1, [r1]
        add     r0, r0, r1
        ldr     r1, =newest
        ldr     r1, [r1]
        sub     r0, r1, r0
        ldr     r1, =1023
        and     r0, r1
        lsl     r0, r0, #1
        ldr     r1, =trail
        ldrh    r0, [r1, r0]
        bx      lr

@ It's got something, worth r0: the tile's in r5.
eaten:  push    {r4, lr}
        mov     r4, r0
        ldr     r1, =score
        ldr     r2, [r1]
        add     r2, r2, r0
        str     r2, [r1]
        ldr     r1, =growing
        ldr     r2, [r1]
        add     r2, #3
        str     r2, [r1]
        ldr     r1, =puff
        str     r5, [r1]
        ldr     r1, =puff_age
        mov     r2, #1
        str     r2, [r1]
        ldr     r0, =0x16               @ up it goes
        ldr     r1, =0xF180
        mov     r2, #32
        lsl     r3, r4, #1
        add     r2, r2, r3
        mov     r3, #14
        bl      effect
        bl      show_score
        pop     {r4, pc}

@ Into a wall, or itself.
bump:   ldr     r0, =over
        mov     r1, #1
        str     r1, [r0]
        ldr     r0, =0x1F
        ldr     r1, =0xF340
        mov     r2, #30
        mov     r3, #50
        bl      effect
        ldr     r1, =REG_SOUND4CNT_L
        ldr     r0, =0xF300
        strh    r0, [r1]
        ldr     r0, =0x8063
        strh    r0, [r1, #4]
        ldr     r0, =playing
        ldr     r0, [r0]
        cmp     r0, #0
        beq     done_going
        ldr     r0, =label_over
        ldr     r1, =WORDS + (9 * 32 + 10) * 2
        ldr     r2, =0x1000
        bl      print
        @ Better than ever? Then it's kept.
        ldr     r0, =score
        ldr     r0, [r0]
        ldr     r1, =best
        ldr     r2, [r1]
        cmp     r0, r2
        bls     done_going
        str     r0, [r1]
        bl      keep_best
        ldr     r0, =label_new
        ldr     r1, =WORDS + (11 * 32 + 8) * 2
        mov     r2, #0
        bl      print
        bl      show_score
        b       done_going
        .pool

@ Puts r0 in the cartridge, with a mark to know it by.
keep_best:
        ldr     r3, =SAVED
        strb    r0, [r3, #4]
        lsr     r0, r0, #8
        strb    r0, [r3, #5]
        ldr     r1, =mark
        mov     r2, #0
1:      ldrb    r0, [r1, r2]
        strb    r0, [r3, r2]
        add     r2, #1
        cmp     r2, #4
        bne     1b
        bx      lr

show_score:
        push    {lr}
        ldr     r0, =score
        ldr     r0, [r0]
        ldr     r1, =WORDS + 8 * 2
        bl      number
        ldr     r0, =best
        ldr     r0, [r0]
        ldr     r1, =WORDS + 25 * 2
        bl      number
        pop     {pc}

@ Four figures of r0, at r1 in the map.
number: push    {r4-r6, lr}
        mov     r4, r1
        ldr     r5, =digits
        mov     r6, #4
        mov     r1, #0
        strb    r1, [r5, r6]
1:      mov     r1, #10
        swi     0x06
        add     r1, #48
        sub     r6, #1
        strb    r1, [r5, r6]
        bne     1b
        mov     r0, r5
        mov     r1, r4
        ldr     r2, =0x1000
        bl      print
        pop     {r4-r6, pc}

@ Where everything is, for the sprites.
show:   push    {r4-r7, lr}
        bl      no_sprites
        ldr     r7, =shadow
        bl      where                   @ itself: the tile, and as far as it's got
        mov     r1, #31
        and     r1, r0
        lsl     r4, r1, #3
        lsr     r5, r0, #5
        lsl     r5, r5, #3
        ldr     r0, =moved
        ldr     r0, [r0]
        ldr     r1, =heading
        ldr     r6, [r1]
        cmp     r6, #0
        bne     1f
        add     r4, r4, r0
1:      cmp     r6, #1
        bne     2f
        add     r5, r5, r0
2:      cmp     r6, #2
        bne     3f
        sub     r4, r4, r0
3:      cmp     r6, #3
        bne     4f
        sub     r5, r5, r0
4:      sub     r4, #4
        sub     r5, #4
        @ Looking that way: the BIOS works out how a sprite's turned.
        lsl     r0, r6, #14
        neg     r0, r0
        ldr     r1, =digits
        ldr     r2, =256
        strh    r2, [r1]
        strh    r2, [r1, #2]
        strh    r0, [r1, #4]
        mov     r0, r1
        ldr     r1, =shadow + 6
        mov     r2, #1
        mov     r3, #8
        swi     0x0F
        ldr     r0, =255
        and     r5, r0
        ldr     r0, =over               @ (it blinks if it's bumped into something)
        ldr     r0, [r0]
        lsr     r0, r0, #4
        bcs     5f
        ldr     r0, =0x100
        orr     r5, r0
        strh    r5, [r7]
        ldr     r0, =0x1FF
        and     r4, r0
        ldr     r0, =1 << 14
        orr     r4, r0
        strh    r4, [r7, #2]
        ldr     r0, =1 << 10
        strh    r0, [r7, #4]
5:      add     r7, #8
        ldr     r0, =berry
        ldr     r0, [r0]
        mov     r1, #4
        ldr     r2, =time
        ldr     r2, [r2]
        lsl     r2, r2, #2
        bl      thing
        ldr     r0, =star_time
        ldr     r0, [r0]
        cmp     r0, #0
        beq     6f
        cmp     r0, #90                 @ (and that does when it's going)
        bhi     8f
        lsr     r0, r0, #3
        bcs     6f
8:      ldr     r0, =star
        ldr     r0, [r0]
        mov     r1, #8
        ldr     r2, =time
        ldr     r2, [r2]
        lsl     r2, r2, #3
        bl      thing
6:      ldr     r2, =puff_age
        ldr     r1, [r2]
        cmp     r1, #0
        beq     7f
        add     r1, #1
        cmp     r1, #16
        bne     9f
        mov     r1, #0
9:      str     r1, [r2]
        ldr     r0, =puff
        ldr     r0, [r0]
        mov     r1, #12
        mov     r2, #0
        bl      thing
7:      pop     {r4-r7, pc}

@ A sprite on the tile in r0: r1 is its picture, and it bobs on the sine of r2. It goes at r7, which moves on.
thing:  push    {r4, r5, lr}
        mov     r4, r0
        mov     r5, r1
        mov     r0, r2
        bl      sine
        asr     r0, r0, #7
        lsr     r1, r4, #5
        lsl     r1, r1, #3
        add     r0, r0, r1
        sub     r0, #5
        strh    r0, [r7]
        mov     r1, #31
        and     r1, r4
        lsl     r1, r1, #3
        sub     r1, #4
        mov     r0, #1
        lsl     r0, r0, #14
        orr     r1, r0
        strh    r1, [r7, #2]
        lsr     r0, r0, #4
        orr     r0, r5
        strh    r0, [r7, #4]
        add     r7, #8
        pop     {r4, r5, pc}
        .pool

ways:   .byte   KEY_RIGHT, KEY_DOWN, KEY_LEFT, KEY_UP
steps_to: .hword 1, 32, -1, -32
posts:  .byte   8, 6, 9, 6, 20, 6, 21, 6, 8, 15, 9, 15, 20, 15, 21, 15, 14, 10, 15, 10, 14, 11, 15, 11, 0
title:  .asciz  "B U R R O W"
label_start: .asciz "PRESS START"
label_score: .asciz "SCORE"
label_best: .asciz "BEST"
label_over: .asciz "THAT HURT!"
label_new: .asciz "THE BEST YET!"
mark:   .ascii  "BRRW"
        .align
        .ascii  "SRAM_V113"             @ (what tells emulators, and those who make cartridges, that it saves)
        .align
palette: .rgb   0x2A1C18, 0xFFFFFF, 0x3A2418, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xFFD860, 0x3A2418, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0, 0, 0, 0, 0x4A3024, 0x644434, 0x38241C, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0x5A2848, 0xFFC0D0, 0xF088A8, 0xC86088, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0, 0, 0, 0, 0, 0, 0, 0, 0x90B0A8, 0x6A8C88, 0x3C5658, 0, 0, 0, 0
palette_end:
thing_colours:
        .rgb    0, 0x5A2848, 0xFFFFFF, 0xFFC0D0, 0xF088A8, 0xC86088, 0x902850, 0x701030, 0x3A7030, 0x70C048, 0xF04058, 0xB82048, 0xA06010, 0xFFD840, 0xE8D0B0, 0
        .include "lib/burrow.s"
