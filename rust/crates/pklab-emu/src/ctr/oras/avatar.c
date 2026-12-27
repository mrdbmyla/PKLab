#include <stdint.h>

typedef uint32_t U;
typedef uint16_t H;
typedef uint8_t B;
#define W(a) (*(volatile U *)(a))
#define HALF(a) (*(volatile H *)(a))
#define GHOST 0x500
#define BYTE(a) (*(volatile B *)(a))
#define CALL(at, result, ...) ((result (*)(__VA_ARGS__))(at))

typedef struct { U id; H zone; B dir, reserved; float x,y,z; } Friend;
typedef struct { U magic, version, beat, count; Friend row[3]; } Mail;
typedef struct { U model, id; float x,z; U moving, action; } Owner;
typedef struct {
    volatile U stage;
    U ticks, fm, manager, zone, beat, stale, dll, event;
    Owner owner[3];
} State;
_Static_assert(sizeof(Mail)==76 && sizeof(State)<=4096, "layout");
#define S ((State *)0x006af000)
#define M ((const volatile Mail *)0x00579700)

static int heap(U a) {
    return a>=0x08000000 && a<0x0ffff000 && !(a&3);
}

static int valid(float f) {
    return f>-70000.f && f<70000.f;
}

static void reset(void) {
    S->fm=0;
    for (U i=0;i<3;i++) S->owner[i].model=0;
}

static U create(U manager,U obj,const volatile Friend *f) {
    U base=W(manager+0x369c), cap=HALF(manager+0x36a0);
    if (!heap(base) || !cap || cap>64 || base>0x10000000-cap*0xab0) return 0;
    U used=0;
    for (U j=0;j<cap;j++) used+=W(base+j*0xab0+4)&1;
    if (used+4>=cap || used>=28) return 0;
    H hdr[24] __attribute__((aligned(8)));
    for (U j=0;j<24;j++) hdr[j]=HALF(0x005871bc+2*j);
    hdr[0]=obj;
    hdr[1]=171;
    hdr[3]=hdr[5]=0;
    hdr[6]=f->dir;
    hdr[20]=f->x>0 ? (U)(f->x/18.f) : 0;
    hdr[21]=f->z>0 ? (U)(f->z/18.f) : 0;
    *(float *)&hdr[22]=f->y;
    S->stage=3;
    U mm=CALL(0x003f5830,U,U,H*,U,U)(manager,hdr,f->zone,0);
    if (!heap(mm) || HALF(mm+12)!=obj || !(W(mm+4)&1)) return 0;
    W(mm+4)|=GHOST;
    S->stage=4;
    CALL(0x003f60fc,void,U,U)(manager,mm);
    return mm;
}

static void place(Owner *o,const volatile Friend *f,U fm,U dll) {
    U mm=o->model;
    W(mm+4)|=GHOST;
    if (BYTE(mm+0xa1c)!=2 || !heap(W(mm+0x8a0))) return;
    U terrain=W(fm+0x10c);
    if (!heap(terrain)) return;
    float in[14] __attribute__((aligned(8)))={0};
    U out[16] __attribute__((aligned(8)))={0};
    in[1]=f->x; in[2]=f->y; in[3]=f->z;
    in[7]=in[9]=in[12]=1.f;
    S->stage=5;
    CALL(dll+0x86ef8,void,U*,U,U,float*)(out,W(terrain+0x7c),terrain,in);
    S->stage=6;
    CALL(0x003f2354,void,U,U*)(mm,out);
    CALL(0x003f2e04,void,U)(mm);
    U dm=CALL(0x004e3d94,U,U)(mm);
    S->stage=7;
    if (dm) CALL(dll+0x8710c,void,U)(dm);
    CALL(0x003f4918,void,U,U)(mm,0x40000000);
    CALL(0x003f11fc,void,U,U)(mm,f->dir);
    float dx=in[1]-o->x, dz=in[3]-o->z;
    if (dx!=0 || dz!=0) {
        o->moving=5;
        o->action=(dx*dx+dz*dz>3.f) ? 30 : 29;
        o->x=in[1]; o->z=in[3];
    }
    S->stage=8;
    if (o->moving) {
        o->moving--;
        if (CALL(0x004e3fd0,U,U)(mm))
            CALL(0x003fae50,void,U,U,U)(mm,o->action,f->dir);
    }
}

void update(U gs,U after) {
    S->stage=1;
    if (!after) {
        S->ticks++;
        if (S->beat!=M->beat) { S->beat=M->beat; S->stale=0; }
        else if (S->stale<30) S->stale++;
    }
    if (!heap(gs) || gs!=W(0x0062f7c4)) { reset(); return; }
    U gm=W(gs+0x1c), fm=W(gs+0x48), evm=W(gs+0x18);
    U dll=W(0x0019c354)-0x8ee38;
    S->dll=dll;
    if (!heap(gm) || !heap(fm) || !heap(evm) || !dll || (dll&4095) || dll>=0x40000000) {
        reset(); return;
    }
    U manager=W(gm+0x20), zone=HALF(fm+0xf0);
    if (!heap(manager)) { reset(); return; }
    if (fm!=S->fm || manager!=S->manager) reset();
    S->fm=fm; S->manager=manager; S->zone=zone;
    U ev=W(evm), vt=heap(ev) ? W(ev) : 0;
    S->event=ev;
    int free=!ev || vt==dll+0x107800 || vt==0x005ded7c;
    if (after && free) return;
    U n=free && S->stale<30 && M->magic==0x4d4c4b50 && M->version==0x30001 && M->count<=3 ? M->count : 0;
    U spawned=0;
    for (U i=0;i<3;i++) {
        Owner *o=&S->owner[i];
        const volatile Friend *f=&M->row[i];
        U obj=0xd0+i;
        int want=i<n && f->zone==zone && zone>=2 && zone<=614 && f->id &&
            f->dir<4 && valid(f->x) && valid(f->y) && valid(f->z);
        if (!o->model && !want) continue;
        S->stage=2;
        U existing=CALL(0x004e3674,U,U,U)(manager,obj);
        if (o->model && (o->model!=existing || !(W(existing+4)&1) || HALF(existing+12)!=obj))
            o->model=0;
        if (o->model && (!want || o->id!=f->id)) {
            S->stage=9;
            CALL(0x003f6c70,void,U,U)(manager,o->model);
            o->model=0;
            continue;
        }
        if (!want || after) continue;
        if (!o->model) {
            if (existing || spawned) continue;
            spawned=1;
            o->model=create(manager,obj,f);
            if (!o->model) continue;
            o->id=f->id;
            o->x=f->x; o->z=f->z; o->moving=0;
        }
        place(o,f,fm,dll);
    }
    S->stage=10;
}
