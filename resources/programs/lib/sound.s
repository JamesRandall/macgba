@ The sound. The console's own four channels play the tune, a broken chord,
@ the bass and the drums; and a small mixer plays the rest, a chord that's
@ held and a kick, through the first of the two that take samples.
@
@ It's 18157 samples a second, which is exactly 304 to a frame: so each frame
@ makes the next one's, and the end of the picture swaps them.

        .equ    SAMPLES, 304
        .equ    PERIOD, 924             @ clocks to a sample
        .equ    ROWS,   7               @ frames to a row of the tune

        .section .iwram
        .arm
@ The end of a frame: starts on the samples that are ready. (From `irq`, with r3 the registers.)
sound_swap:
        ldr     r2, =mixing
        ldr     r1, [r2]
        eor     r1, r1, #1
        str     r1, [r2]
        ldr     r0, =buffers
        cmp     r1, #0                  @ what was being mixed is what's to be heard
        addeq   r0, r0, #SAMPLES
        mov     r1, #0
        str     r1, [r3, #0xC4]
        str     r0, [r3, #0xBC]
        add     r1, r3, #0xA0
        str     r1, [r3, #0xC0]
        ldr     r1, =0xB6000000         @ as the queue empties, a few at a time
        str     r1, [r3, #0xC4]
        bx      lr
        .pool

@ Makes a frame's samples. Each voice is a wave of 32 numbers, gone through at its own speed.
@ (They're 25 and 64 more than they should be, as only bytes with no sign can be looked up so quickly.)
mix:    stmfd   sp!, {r4-r11, lr}
        ldr     r0, =mixing
        ldr     r0, [r0]
        ldr     r1, =buffers
        cmp     r0, #0
        addne   r1, r1, #SAMPLES
        ldr     r2, =voices
        ldmia   r2, {r4-r11}            @ where each is, and how far it goes
        ldr     r2, =waves
        mov     r3, #SAMPLES
1:      add     r4, r4, r8
        ldrb    r12, [r2, r4, lsr #27]
        add     r5, r5, r9
        ldrb    lr, [r2, r5, lsr #27]
        add     r12, r12, lr
        add     r6, r6, r10
        ldrb    lr, [r2, r6, lsr #27]
        add     r12, r12, lr
        sub     r12, r12, #75
        ldr     lr, =loud
        ldrb    lr, [lr]
        mul     r0, r12, lr
        add     r7, r7, r11
        add     r12, r2, #32
        ldrb    r12, [r12, r7, lsr #27]
        sub     r12, r12, #64
        ldr     lr, =kick
        ldrb    lr, [lr]
        mla     r0, r12, lr, r0
        mov     r0, r0, asr #7
        strb    r0, [r1], #1
        subs    r3, r3, #1
        bne     1b
        ldr     r2, =voices
        stmia   r2, {r4-r7}
        ldmfd   sp!, {r4-r11, lr}
        bx      lr
        .pool
waves:  .byte   25, 30, 35, 39, 43, 46, 48, 49, 49, 48, 46, 43, 40, 37, 34, 31, 28, 25, 21, 17, 13, 9, 6, 3, 1, 0, 0, 1, 4, 8, 13, 19
        .sineb  32, 60, 64

        .section .bss
        .align  2
mixing: .space  4                       @ which buffer's being made
buffers: .space SAMPLES * 2
voices: .space  32
loud:   .space  4                       @ how loud the chord is, and the kick
kick:   .space  4
tune_at: .space 4                       @ where in the tune it is
row:    .space  4
frames: .space  4
quiet:  .space  4                       @ frames the first channel's still busy with an effect

        .text
        .thumb
start_sound:
        push    {lr}
        ldr     r1, =REG_SOUNDCNT_L
        mov     r0, #0x80
        strh    r0, [r1, #4]
        ldr     r0, =0xFF55             @ all four on both sides
        strh    r0, [r1]
        ldr     r0, =0x0B06             @ the samples by timer 0, on both sides
        strh    r0, [r1, #2]
        @ The bass's wave.
        ldr     r1, =REG_SOUND3CNT_L
        mov     r0, #0x40               @ (what's written goes in the bank that isn't playing)
        strh    r0, [r1]
        ldr     r0, =bass_wave
        ldr     r1, =REG_WAVE_RAM0
        mov     r2, #16
        bl      copy
        ldr     r1, =REG_SOUND3CNT_L
        mov     r0, #0x80
        strh    r0, [r1]
        ldr     r1, =REG_TM0CNT_L
        ldr     r0, =0x800000 | (0x10000 - PERIOD)
        str     r0, [r1]
        ldr     r1, =frames
        mov     r0, #1
        str     r0, [r1]
        pop     {pc}

@ Once a frame.
music:  push    {r4-r7, lr}
        ldr     r3, =mix
        bl      call_r3
        @ The kick falls away, in how loud it is and how high; and the chord fades slowly.
        ldr     r1, =kick
        ldrb    r0, [r1]
        cmp     r0, #0
        beq     1f
        sub     r0, #12
        bcs     2f
        mov     r0, #0
2:      strb    r0, [r1]
        ldr     r1, =voices
        ldr     r0, [r1, #28]
        lsr     r2, r0, #2
        sub     r0, r0, r2
        str     r0, [r1, #28]
1:      ldr     r1, =loud
        ldrb    r0, [r1]
        cmp     r0, #40
        bls     3f
        sub     r0, #1
        strb    r0, [r1]
3:      ldr     r1, =quiet
        ldr     r0, [r1]
        cmp     r0, #0
        beq     4f
        sub     r0, #1
        str     r0, [r1]
4:      ldr     r1, =frames
        ldr     r0, [r1]
        sub     r0, #1
        str     r0, [r1]
        beq     5f
        b       done
5:      mov     r0, #ROWS
        str     r0, [r1]

        @ The next row.
        ldr     r4, =tune_at
        ldr     r5, =order
        ldr     r0, [r4]
        ldrb    r1, [r5, r0]
        cmp     r1, #255
        bne     1f
        mov     r0, #8                  @ round again, but not the opening
        str     r0, [r4]
        ldrb    r1, [r5, r0]
1:      mov     r2, #160                @ 32 rows of 5
        mul     r1, r2
        ldr     r6, =patterns
        add     r6, r6, r1
        ldr     r3, =row
        ldr     r1, [r3]
        lsl     r2, r1, #2
        add     r2, r2, r1
        add     r6, r6, r2
        add     r1, #1
        cmp     r1, #32
        bne     2f
        mov     r1, #0
        ldr     r0, [r4]
        add     r0, #1
        str     r0, [r4]
2:      str     r1, [r3]
        ldr     r7, =rates

        ldrb    r0, [r6]                @ the tune
        ldr     r1, =quiet
        ldr     r1, [r1]
        cmp     r1, #0
        bne     3f
        cmp     r0, #0
        beq     3f
        ldr     r1, =REG_SOUND1CNT_L
        mov     r2, #8
        strh    r2, [r1]
        ldr     r2, =0xA480
        strh    r2, [r1, #2]
        bl      note
        strh    r0, [r1, #4]
3:      ldrb    r0, [r6, #1]            @ the broken chord
        cmp     r0, #0
        beq     4f
        ldr     r1, =REG_SOUND2CNT_L
        ldr     r2, =0x6240
        strh    r2, [r1]
        bl      note
        strh    r0, [r1, #4]
4:      ldrb    r0, [r6, #2]            @ the bass
        cmp     r0, #0
        beq     5f
        ldr     r1, =REG_SOUND3CNT_L
        ldr     r2, =0x2000
        strh    r2, [r1, #2]
        bl      note
        strh    r0, [r1, #4]
5:      ldrb    r0, [r6, #3]            @ the drums
        cmp     r0, #0
        beq     8f
        cmp     r0, #1
        bne     6f
        ldr     r1, =kick
        mov     r0, #130
        strb    r0, [r1]
        ldr     r1, =voices
        ldr     r0, =60000000
        str     r0, [r1, #28]
        b       8f
6:      ldr     r1, =REG_SOUND4CNT_L
        ldr     r2, =0x8100
        ldr     r3, =0x8034
        cmp     r0, #2
        beq     7f
        ldr     r2, =0x3100
        ldr     r3, =0x8011
7:      strh    r2, [r1]
        strh    r3, [r1, #4]
8:      ldrb    r0, [r6, #4]            @ the chord to hold
        cmp     r0, #0
        beq     done
        ldr     r1, =loud
        mov     r2, #100
        strb    r2, [r1]
        sub     r0, #1
        lsl     r0, r0, #2
        ldr     r4, =chords
        add     r4, r4, r0
        ldr     r5, =voices + 16
        mov     r6, #3
9:      ldrb    r0, [r4]
        sub     r0, #1
        mov     r1, #12
        swi     0x06                    @ which octave, and which note of it
        lsl     r1, r1, #2
        ldr     r2, =steps
        ldr     r1, [r2, r1]
        lsl     r1, r0
        stmia   r5!, {r1}
        add     r4, #1
        sub     r6, #1
        bne     9b
done:   pop     {r4-r7, pc}

@ A note's number as the channels want it, and to start it again.
note:   lsl     r0, r0, #1
        ldrh    r0, [r7, r0]
        mov     r3, #0x80
        lsl     r3, r3, #8
        orr     r0, r3
        bx      lr

@ An effect, on the first channel for r3 frames: r0 its sweep, r1 its shape, r2 its note.
effect: push    {r4, lr}
        ldr     r4, =quiet
        str     r3, [r4]
        ldr     r4, =REG_SOUND1CNT_L
        strh    r0, [r4]
        strh    r1, [r4, #2]
        ldr     r3, =rates
        lsl     r2, r2, #1
        ldrh    r2, [r3, r2]
        mov     r3, #0x80
        lsl     r3, r3, #8
        orr     r2, r3
        strh    r2, [r4, #4]
        pop     {r4, pc}
        .pool
bass_wave: .byte 0x02, 0x46, 0x8A, 0xCE, 0xFF, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32, 0x11, 0x00, 0x00, 0x01
        .align
        .include "song.s"
        .align
