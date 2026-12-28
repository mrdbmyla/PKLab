#include <stdint.h>
#include GAME

typedef uint32_t U;
typedef uint16_t H;
typedef uint8_t B;
#define W(a) (*(volatile U *)(a))
#define HALF(a) (*(volatile H *)(a))
#define CALL(at, result, ...) ((result (*)(__VA_ARGS__))(at))
#define VIRTUAL(obj, slot, result, ...) CALL(W(W(obj)+(slot)), result, __VA_ARGS__)
#define WARDROBE(m) ((m)+0x1c4+SHIFT)
#define HEAP(m) ((m)+0xcc+SHIFT/2)
#define ALLOCATOR(m) W((m)+0x18c+SHIFT)
#define FACTORY(m) ((m)+0x1a8+SHIFT)
#define FIELD(m) W((m)+0x1b0+SHIFT)
#define ROOM(m,i) ((m)+0xd8+SHIFT/2+4*(i))
#define OBJECT(m,i) W((m)+0xc+4*(i))
#define HAS_WORK 0xbc
#define HAS_MODEL 0xc0
#define MODEL 0xf8
#define FIRST 2
#define LAST 30
#define NAME 0x504b0000
#define BITS 0x1f

typedef struct { U id; H zone; B dir, girl; float x,y,z; } Friend;
typedef struct { U magic, version, beat, count; Friend row[3]; } Mail;
typedef struct { U slot, id, girl; float x,z,sin,cos,pace; U moving, action; } Owner;
typedef struct {
    volatile U stage;
    U ticks, manager, beat, stale;
    float place[3];
    U parts, waited;
    H outfit[20];
    Owner owner[3];
} State;
_Static_assert(sizeof(Mail)==76 && sizeof(State)<=4096, "layout");
#define S ((State *)(PAGE+0x1000))
#define M ((const volatile Mail *)(PAGE+0x100))

static int heap(U a) {
    return a>=0x30000000 && a<0x38000000 && !(a&3);
}

static int valid(float f) {
    return f>-70000.f && f<70000.f;
}

static float root(float f) {
    __asm__("vsqrt.f32 %0,%0" : "+t"(f));
    return f;
}

static void reset(U manager) {
    S->manager=manager;
    S->parts=0;
    for (U i=0;i<3;i++) S->owner[i].slot=0;
}

static U name(U i) { return NAME+i; }

static int owned(U manager,const Owner *o,U i) {
    U obj=OBJECT(manager,o->slot);
    return heap(obj) && W(obj+HAS_WORK) && W(obj+0x28)==name(i);
}

static void hide(U manager,Owner *o,U i) {
    if (owned(manager,o,i)) CALL(REMOVE,void,U,U)(manager,o->slot);
    o->slot=0;
}

static U sex(U manager) { return W(OBJECT(manager,0)+0x6c); }

static int spare(U room,U size) {
    return heap(room) && VIRTUAL(room,0x2c,U,U)(room)>=size;
}

static int loaded(U manager) {
    return CALL(IS_LOADED,U,U,H*)(WARDROBE(manager),S->outfit) &&
        CALL(IS_LOADED_BODY,U,U,U)(FACTORY(manager),S->outfit[0]);
}

static int ready(U manager,U girl) {
    U wardrobe=WARDROBE(manager), mine=W(wardrobe+0x80);
    H *outfit=S->outfit;
    if (girl==sex(manager)) return 1;
    if (S->parts==3) return 1;
    if (!S->parts) {
        U own=W(OBJECT(manager,0)+0x70);
        if (!heap(own) || !spare(FIELD(manager),0x180000) || !spare(W(wardrobe+0x20),0xa0000)) return 0;
        S->stage=2;
        CALL(girl ? HEROINE : HERO,void,H*)(outfit);
        outfit[19]=HALF(own+38);
        CALL(LOAD_BODY,void,U,U,U)(FACTORY(manager),FIELD(manager),girl);
        CALL(LOAD,void,U,H*)(wardrobe,outfit);
        S->parts=1;
        return 0;
    }
    S->stage=3;
    if (S->parts==1) {
        if (!loaded(manager)) return 0;
        CALL(SETUP_BODY,void,U,U,U)(FACTORY(manager),ALLOCATOR(manager),girl);
        CALL(SETUP,void,U,U,H*)(wardrobe,ALLOCATOR(manager),outfit);
        S->parts=2;
    } else if (CALL(WAIT,U,U,U,H*)(wardrobe,ALLOCATOR(manager),outfit)) S->parts=3;
    W(wardrobe+0x80)=mine;
    return 0;
}

static void forget(U manager) {
    if (!S->parts) return;
    for (U i=0;i<3;i++)
        if (S->owner[i].slot && S->owner[i].girl!=sex(manager)) S->waited=0;
    if (S->waited++<3) return;
    if (S->parts==1 && !loaded(manager)) return;
    S->stage=4;
    CALL(UNLOAD,void,U,H*)(WARDROBE(manager),S->outfit);
    CALL(UNLOAD_BODY,void,U,U)(FACTORY(manager),S->outfit[0]);
    S->parts=0;
}

static void face(Owner *o,float x,float z,float part) {
    float far=root(x*x+z*z);
    float s=o->sin+(x/far-o->sin)*part, c=o->cos+(z/far-o->cos)*part;
    float size=root(s*s+c*c);
    if (size<0.1f) { s=x/far; c=z/far; size=1.f; }
    o->sin=s/size; o->cos=c/size;
}

static void turn(const Owner *o,float *q) {
    float w=root(o->cos>-1.f ? (1.f+o->cos)*0.5f : 0.f);
    q[0]=q[2]=0.f;
    q[3]=w;
    q[1]=w>0.01f ? o->sin/(2.f*w) : 1.f;
}

static void show(U manager,Owner *o,U i,const volatile Friend *f) {
    U slot=LAST;
    while (slot>=FIRST) {
        U obj=OBJECT(manager,slot);
        if (!heap(obj)) return;
        if (!W(obj+HAS_WORK) && !W(obj+HAS_MODEL)) break;
        slot--;
    }
    U wardrobe=WARDROBE(manager), mine=W(wardrobe+0x80), player=OBJECT(manager,0), room=W(ROOM(manager,slot));
    U space=i==0 ? W(HEAP(manager)) : i==1 ? W(wardrobe+0x20) : FIELD(manager);
    if (slot<FIRST || !spare(space,0x4c000)) return;
    static const signed char side[4][2]={{0,-1},{0,1},{-1,0},{1,0}};
    o->sin=side[f->dir&3][0]; o->cos=side[f->dir&3][1];
    U work[10]={0}, look[27]={0};
    float *at=(float *)&work[2], *pose=(float *)look;
    work[0]=name(i);
    at[0]=pose[0]=f->x; at[1]=pose[1]=f->y; at[2]=pose[2]=f->z;
    turn(o,&at[3]);
    turn(o,&pose[3]);
    work[9]=0xffff;
    for (U k=7;k<27;k++) look[k]=W(player+0x50+4*k);
    if (f->girl!=look[7]) { look[7]=f->girl; look[8]=(U)S->outfit; }
    S->stage=5;
    CALL(ADD_WORK,void,U,U,U*)(manager,slot,work);
    S->stage=6;
    W(wardrobe+0x80)=f->girl;
    W(ROOM(manager,slot))=space;
    CALL(ADD_MODEL,void,U,U,U*,U)(manager,slot,look,0);
    W(ROOM(manager,slot))=room;
    W(wardrobe+0x80)=mine;
    o->slot=slot; o->id=f->id; o->girl=f->girl;
    o->x=f->x; o->z=f->z; o->pace=0.f; o->moving=0; o->action=~0u;
}

static void place(U manager,Owner *o,const volatile Friend *f) {
    U obj=OBJECT(manager,o->slot);
    float at[7];
    at[0]=f->x; at[1]=f->y; at[2]=f->z;
    float x=at[0]-o->x, z=at[2]-o->z, far=root(x*x+z*z);
    if (far>0.5f) {
        o->pace+=(far-o->pace)*0.25f;
        face(o,x,z,0.35f);
        o->moving=6;
        o->x=at[0]; o->z=at[2];
    } else if (o->moving) o->moving--;
    turn(o,&at[3]);
    for (U k=0;k<7;k++) ((volatile float *)(obj+0x30))[k]=at[k];
    U model=W(obj+MODEL);
    if (!W(obj+HAS_MODEL) || !heap(model)) return;
    S->stage=7;
    CALL(SET_PLACE,void,U,float*)(model,at);
    CALL(SET_TURN,void,U,float*)(model,&at[3]);
    U gait=f->dir>>2;
    U action=o->moving ? (gait==2 || (!gait && o->pace>RUN) ? 2 : 1) : 0;
    if (action==o->action) return;
    S->stage=8;
    VIRTUAL(model,0x34,void,U,U,U,U,U)(model,action,1,0,BITS);
    o->action=action;
}

static void publish(U manager) {
    U player=OBJECT(manager,0), model=heap(player) ? W(player+MODEL) : 0;
    U node=heap(model) && W(player+HAS_MODEL) ? W(model+4) : 0;
    for (U k=0;k<3;k++) S->place[k]=heap(node) ? ((volatile float *)(node+0x20))[k] : 1e9f;
}

void update(U manager,U after) {
    S->stage=1;
    if (!heap(manager) || !heap(OBJECT(manager,0))) return;
    if (after) { publish(manager); return; }
    S->ticks++;
    if (S->beat!=M->beat) { S->beat=M->beat; S->stale=0; }
    else if (S->stale<30) S->stale++;
    if (manager!=S->manager) reset(manager);
    U n=!W(EVENT) && !W(EVENT+0xc) && S->stale<30 && M->magic==0x4d4c4b50 &&
        M->version==0x30001 && M->count<=3 ? M->count : 0;
    U zone=HALF(ZONE), spawned=0;
    for (U i=0;i<3;i++) {
        Owner *o=&S->owner[i];
        const volatile Friend *f=&M->row[i];
        int want=i<n && W(OBJECT(manager,0)+HAS_MODEL) && f->zone==zone && f->id && f->dir<12 && f->girl<2 &&
            valid(f->x) && valid(f->y) && valid(f->z);
        if (o->slot && !owned(manager,o,i)) o->slot=0;
        if (o->slot && (!want || o->id!=f->id || o->girl!=f->girl)) {
            hide(manager,o,i);
            continue;
        }
        if (!want) continue;
        if (f->girl!=sex(manager)) S->waited=0;
        if (!o->slot) {
            if (spawned || !ready(manager,f->girl)) continue;
            spawned=1;
            show(manager,o,i,f);
            if (!o->slot) continue;
        }
        place(manager,o,f);
    }
    forget(manager);
    S->stage=10;
}
