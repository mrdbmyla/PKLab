#include GAME
#ifndef KEEP
#define KEEP mov r4,r0
#endif
.syntax unified
.arm
.section .entry,"ax"
.global entry
entry:
    push {r4-r6,lr}
    mov r4,r0
    push {r0-r3}
    mov r1,#0
    bl update
    pop {r0-r3}
    bl original
    mov r5,r0
    mov r0,r4
    mov r1,#1
    bl update
    mov r0,r5
    pop {r4-r6,pc}
original:
    push {r4-r6,lr}
    KEEP
    ldr pc,=HOOK+8
.ltorg
.global memset
memset:
    mov r3,r0
1:
    subs r2,r2,#1
    strbpl r1,[r3],#1
    bpl 1b
    bx lr
.section .mail,"a"
.ascii "PKLM"
.short 1,3
.space 68
