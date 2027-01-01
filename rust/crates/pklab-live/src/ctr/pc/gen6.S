#include GAME
.syntax unified
.arm
.global stub
stub:
    ldr r0,[r4,#0x18]
    ldr r1,[r0]
    ldr r2,[r0,#8]
    ldr r3,[r0,#0xc]
    orr r1,r1,r2
    orrs r1,r1,r3
    bne 1f
    push {r5,r6,r7,lr}
    mov r6,r0
    bl HEAP
    mov r1,r0
    mov r0,#SIZE
    bl ALLOC
    movs r5,r0
    beq 2f
    mov r0,r6
    bl HEAP
    mov r1,r0
    mov r0,r5
    bl CTOR
    mov r5,r0
    mov r1,r0
    mov r0,r6
    bl PUSH
    sub sp,sp,#8
    mov r3,#0
    str r3,[sp]
    mov r0,r5
    mov r1,#4
    mov r2,#0
    bl SETTER
    add sp,sp,#8
2:
    pop {r5,r6,r7,lr}
1:
    mov r0,r4
    b BACK
.ltorg
