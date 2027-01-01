#include GAME
.syntax unified
.arm
.global stub
stub:
    ldr r1,[r0]
    ldr r2,[r0,#8]
    orrs r1,r1,r2
    bne 1f
    push {r0,r4,r5,lr}
    ldr r4,=GM
    ldr r4,[r4]
    ldr r1,[r4,#0x20]
    cmp r1,r0
    bne 2f
    ldr r1,[r4,#0x24]
    cmp r1,#0
    beq 2f
    mov r0,r4
    mov r1,#0
    mov r2,#0
    bl APP
    adr r1,between
    str r1,[r0,#0x30]
2:
    pop {r0,r4,r5,lr}
1:
    push {r4,r5,r6,lr}
    b MAIN+4
between:
    push {r4,lr}
    ldr r0,=GM
    ldr r0,[r0]
    bl BOX
    cmp r0,#0
    movne r1,#0
    strbne r1,[r0,#0x54]
    strne r1,[r0,#0xb4]
    pop {r4,pc}
.ltorg
