@ What every program here starts with: the cartridge's header, somewhere to
@ put interrupts, and a few things they all need.
@
@ Begin with a `.header`, include this, and write `main` in Thumb.

        .equ    VRAM,   0x06000000
        .equ    SPRITES, 0x06010000
        .equ    PALETTE, 0x05000000
        .equ    OAM,    0x07000000
        .equ    IRQ_VECTOR, 0x03007FFC
        .equ    IRQ_SEEN, 0x03007FF8

        .equ    KEY_A,  1
        .equ    KEY_B,  2
        .equ    KEY_SELECT, 4
        .equ    KEY_START, 8
        .equ    KEY_RIGHT, 16
        .equ    KEY_LEFT, 32
        .equ    KEY_UP, 64
        .equ    KEY_DOWN, 128
        .equ    KEY_R,  256
        .equ    KEY_L,  512

        .arm
start:  mov     r0, #0x12               @ interrupts have a stack of their own
        msr     cpsr_c, r0
        ldr     sp, =0x03007FA0
        mov     r0, #0x1F
        msr     cpsr_c, r0
        ldr     sp, =0x03007F00

        @ What runs in the fast memory is kept in the cartridge until now.
        ldr     r0, =__iwram_lma
        ldr     r1, =__iwram_start
        ldr     r2, =__iwram_end
1:      cmp     r1, r2
        ldrlo   r3, [r0], #4
        strlo   r3, [r1], #4
        blo     1b
        ldr     r1, =__bss_start
        ldr     r2, =__bss_end
        mov     r3, #0
2:      cmp     r1, r2
        strlo   r3, [r1], #4
        blo     2b

        ldr     r0, =irq
        ldr     r1, =IRQ_VECTOR
        str     r0, [r1]
        mov     r1, #0x04000000
        ldr     r0, =0x4317             @ the cartridge as quick as it goes, reading ahead
        add     r2, r1, #0x200
        strh    r0, [r2, #4]
        mov     r0, #8                  @ an interrupt at the end of every picture
        strh    r0, [r1, #4]
        mov     r0, #1
        strh    r0, [r2]
        strh    r0, [r2, #8]
        ldr     r0, =main
        bx      r0
        .pool

        .section .iwram
        .arm
@ Every interrupt comes here. BIOS calls that wait for one look at IRQ_SEEN.
irq:    mov     r3, #0x04000000
        ldr     r2, [r3, #0x200]
        and     r2, r2, r2, lsr #16
        add     r1, r3, #0x200
        strh    r2, [r1, #2]
        ldrh    r0, [r3, #-8]
        orr     r0, r0, r2
        strh    r0, [r3, #-8]
        tst     r2, #1
        bxeq    lr
        b       sound_swap

        .section .bss
keys:   .space  2                       @ those that are down, and those that just went down
pressed: .space 2
seed:   .space  4
shadow: .space  1024                    @ the sprites, until there's a gap to copy them in

        .text
        .thumb

@ Copies r2 bytes from r0 to r1, a word at a time.
copy:   lsr     r2, r2, #2
        mov     r3, #1
        lsl     r3, r3, #26
        orr     r2, r3
        swi     0x0B
        bx      lr

@ Clears r1 bytes at r0.
clear:  mov     r2, #0
1:      sub     r1, #4
        str     r2, [r0, r1]
        bgt     1b
        bx      lr

@ Writes the words at r0 in the map at r1. r2 is what's added to each letter: its palette, and where letters start.
print:  push    {r4, lr}
1:      ldrb    r3, [r0]
        cmp     r3, #0
        beq     2f
        sub     r3, #32
        add     r3, r3, r2
        strh    r3, [r1]
        add     r0, #1
        add     r1, #2
        b       1b
2:      pop     {r4, pc}

@ Hides all the sprites.
no_sprites:
        ldr     r0, =shadow
        mov     r1, #128
        mov     r2, #2
        lsl     r2, r2, #8
1:      strh    r2, [r0]
        add     r0, #8
        sub     r1, #1
        bne     1b
        bx      lr

@ Waits for the picture to be finished, shows the sprites, plays the tune and reads the buttons.
next_frame:
        push    {lr}
        swi     0x05
        ldr     r0, =shadow
        ldr     r1, =OAM
        ldr     r2, =1024
        bl      copy
        bl      music
        ldr     r0, =REG_KEYINPUT
        ldrh    r0, [r0]
        ldr     r1, =0x3FF
        eor     r0, r1
        ldr     r2, =keys
        ldrh    r1, [r2]
        strh    r0, [r2]
        bic     r0, r1
        strh    r0, [r2, #2]
        pop     {pc}

@ A number nobody expects, in r0.
random: ldr     r2, =seed
        ldr     r0, [r2]
        ldr     r1, =1664525
        mul     r0, r1
        ldr     r1, =1013904223
        add     r0, r0, r1
        str     r0, [r2]
        lsr     r0, r0, #16
        bx      lr

@ The sine of r0, of 256 to a circle: 256 is one. (cosine is a quarter on.)
cosine: add     r0, #64
sine:   lsl     r0, r0, #24
        lsr     r0, r0, #23
        ldr     r1, =sines
        ldrsh   r0, [r1, r0]
        bx      lr

call_r3: bx     r3

@ Colours the dot at r0 across and r1 down with r2, in the tiles at r3, which are 32 to a row. It uses them all.
plot:   push    {r4, r5, lr}
        lsr     r4, r1, #3
        lsl     r4, r4, #10             @ rows of 32 tiles, 32 bytes each
        add     r3, r3, r4
        lsr     r4, r0, #3
        lsl     r4, r4, #5
        add     r3, r3, r4
        mov     r4, #7
        and     r1, r4
        lsl     r1, r1, #2
        add     r3, r3, r1
        and     r0, r4
        lsl     r0, r0, #2
        lsl     r2, r0
        mov     r5, #15
        lsl     r5, r0
        ldr     r4, [r3]
        bic     r4, r5
        orr     r4, r2
        str     r4, [r3]
        pop     {r4, r5, pc}
        .pool
sines:  .sine   256, 256

        .include "font.s"
        .align
