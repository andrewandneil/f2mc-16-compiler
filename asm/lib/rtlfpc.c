/*
 * rtlfpc.c: the arithmetic behind the floating-point helpers in rtlfp.asm.
 *
 * Compiled with our own fcc907 (tools/mkrtlfp.sh) into rtlfpc.asm; the
 * entry stubs in rtlfp.asm move the helpers' operands (A, RL2, the stack)
 * into C arguments and the results back.
 *
 * Written from specifications only: each rule below was found by running
 * the original library (LIB905M.LIB, linked as a black box) in an emulator
 * on chosen inputs and comparing with a model; see asm/NOTES.md.  Where
 * the original departs from IEEE 754 (denormals, NaNs, out-of-range
 * conversions, one rounding carry in multiplication and division), these
 * routines do the same, so programs give the same results.
 */

typedef unsigned long u32;
typedef unsigned int u16;

#define SGN 0x80000000UL
#define EXP 0x7F800000UL
#define MAN 0x007FFFFFUL

/* ------------------------------------------------------------ single */

static int s_nan(u32 x) { return (x & EXP) == EXP && (x & MAN) != 0; }
static int s_inf(u32 x) { return (x & EXP) == EXP && (x & MAN) == 0; }
/* a zero exponent counts as zero (denormals included) */
static int s_zero(u32 x) { return (x & EXP) == 0; }
static int s_exp(u32 x) { return (int)(x >> 23) & 0xFF; }
/* the mantissa with its hidden bit, at the top of 32 bits (8 guard bits) */
static u32 s_man(u32 x) { return (x << 8) | SGN; }

/*
 * m: 24 bits and 8 guard bits, top bit set; rounded to nearest, ties to
 * even.  A rounding carry out of the mantissa raises the exponent; with
 * `orhid` the hidden bit is then left in place and ORed into the exponent
 * field (as the original's multiplication and division do).  `zmin`: the
 * lowest exponent kept (0 or 1); below it the result is zero.
 */
static u32 s_pack(u32 s, int e, u32 m, int orhid, int zmin)
{
    u32 keep = m >> 8;
    u16 rem = (u16)m & 0xFF;
    int ovf = 0;
    if (rem > 0x80 || rem == 0x80 && (keep & 1))
        keep++;
    if (keep & 0x01000000UL) {
        keep >>= 1;
        e++;
        ovf = 1;
    }
    if (e >= 255)
        return s | EXP;
    if (e < zmin)
        return s;
    if (ovf && orhid)
        return s | ((u32)e << 23) | keep;
    return s | ((u32)e << 23) | (keep & MAN);
}

u32 rtlfp_fadd(u32 a, u32 b)
{
    u32 sa, sb, ma, mb, m, t;
    int ea, eb, d;
    if (s_nan(a))
        return a;
    if (s_nan(b))
        return b;
    if (s_inf(a)) {
        if (s_inf(b) && ((a ^ b) & SGN))
            return (a & SGN) | 0x7F800001UL;
        return a;
    }
    if (s_inf(b))
        return b;
    if (s_zero(a) && s_zero(b))
        return a & b & SGN;
    if (s_zero(a))
        return b;
    if (s_zero(b))
        return a;
    /* the larger magnitude first */
    if ((b & 0x7FFFFFFFUL) > (a & 0x7FFFFFFFUL)) {
        t = a;
        a = b;
        b = t;
    }
    sa = a & SGN;
    sb = b & SGN;
    ea = s_exp(a);
    eb = s_exp(b);
    ma = s_man(a);
    mb = s_man(b);
    d = ea - eb;
    if (d >= 32) {
        mb = 1;
    } else if (d > 0) {
        t = mb << (32 - d);
        mb >>= d;
        if (t)
            mb |= 1;
    }
    if (sa == sb) {
        m = ma + mb;
        if (m < ma) {
            /* a carry out: one place right, the lowest bit dropped */
            m = (m >> 1) | SGN;
            ea++;
        }
    } else {
        m = ma - mb;
        if (m == 0)
            return 0;
    }
    while (!(m & SGN)) {
        m <<= 1;
        ea--;
    }
    return s_pack(sa, ea, m, 0, 1);
}


u32 rtlfp_fmul(u32 a, u32 b)
{
    u32 s, ma, mb, ll, mid, m;
    u16 ah, al, bh, bl;
    int e;
    if (s_nan(a))
        return a ^ (b & SGN);
    if (s_nan(b))
        return b;
    s = (a ^ b) & SGN;
    if (s_inf(a))
        return s_zero(b) ? s | 0x7F800001UL : s | EXP;
    if (s_inf(b))
        return s_zero(a) ? (b & SGN) | 0x7F800001UL : s | EXP;
    if (s_zero(a) || s_zero(b))
        return s;
    ma = (a & MAN) | 0x00800000UL;
    mb = (b & MAN) | 0x00800000UL;
    ah = (u16)(ma >> 16);
    al = (u16)ma;
    bh = (u16)(mb >> 16);
    bl = (u16)mb;
    /* the 48-bit product's top 32 bits, the rest as a sticky bit */
    ll = (u32)al * bl;
    mid = (u32)ah * bl + (u32)al * bh;
    m = ((u32)ah * bh << 16) + mid + (ll >> 16);
    if ((u16)ll)
        m |= 1;
    e = s_exp(a) + s_exp(b) - 126;
    while (!(m & SGN)) {
        m <<= 1;
        e--;
    }
    return s_pack(s, e, m, 1, 0);
}

u32 rtlfp_fdiv(u32 a, u32 b)
{
    u32 s, ma, mb, q, r;
    int e, i, top;
    if (s_nan(a) || s_nan(b))
        return 0x7F800001UL;
    s = (a ^ b) & SGN;
    if (s_inf(a))
        return s_inf(b) ? 0x7F800001UL : s | EXP;
    if (s_inf(b))
        return s;
    if (s_zero(b))
        return s_zero(a) ? 0x7F800001UL : s | EXP;
    if (s_zero(a))
        return s;
    ma = (a & MAN) | 0x00800000UL;
    mb = (b & MAN) | 0x00800000UL;
    /* q = ma * 2^32 / mb, 33 bits: `top` is bit 32 */
    r = ma;
    top = 0;
    if (r >= mb) {
        top = 1;
        r -= mb;
    }
    q = 0;
    for (i = 0; i < 32; i++) {
        r <<= 1;
        q <<= 1;
        if (r >= mb) {
            r -= mb;
            q |= 1;
        }
    }
    if (r)
        q |= 1;
    e = s_exp(a) - s_exp(b) + 126;
    if (top) {
        q = (q >> 1) | (q & 1) | SGN;
        e++;
    }
    while (!(q & SGN)) {
        q <<= 1;
        e--;
    }
    return s_pack(s, e, q, 1, 0);
}

/*
 * Comparison: the new condition code (NZVC in the low four bits of `ps`,
 * the rest kept).  Both zero (zero exponents): Z, with C as it was.
 */
u16 rtlfp_fcmp(u32 a, u32 b, u16 ps)
{
    u16 f;
    u32 x, y;
    if (s_zero(a) && s_zero(b))
        return (ps & 0xFFF1) | 0x04;
    if ((a ^ b) & SGN) {
        f = (a & SGN) ? 0x01 : 0x00;
    } else {
        x = a & 0x7FFFFFFFUL;
        y = b & 0x7FFFFFFFUL;
        if (x == y)
            f = 0x04;
        else if ((x < y) != ((a & SGN) != 0))
            f = 0x09;
        else
            f = 0x00;
    }
    return (ps & 0xFFF0) | f;
}

/* FTEST: the flags of a one-place left shift of the high word (V kept);
 * a high word of zero without its sign gives Z alone */
u16 rtlfp_ftest(u32 a, u16 ps)
{
    u16 h = (u16)(a >> 16);
    u16 r;
    u16 f;
    if (!(h & 0x7FFF))
        return (ps & 0xFFF2) | 0x04;
    r = h << 1;
    f = 0;
    if (r & 0x8000)
        f |= 0x08;
    if (h & 0x8000)
        f |= 0x01;
    return (ps & 0xFFF2) | f;
}

/* float to long: the mantissa moved to the units place, the shift held to
 * 26 places at most, then cut to 32 bits; zero below 1 */
u32 rtlfp_ftol(u32 a)
{
    int e = s_exp(a);
    int sh;
    u32 m, v;
    if (e < 127)
        return 0;
    m = (a & MAN) | 0x00800000UL;
    sh = e - 150;
    if (sh > 26)
        sh = 26;
    if (sh >= 0)
        v = m << sh;
    else
        v = m >> -sh;
    if (a & SGN)
        v = -v;
    return v;
}

u16 rtlfp_ftoi(u32 a)
{
    return (u16)rtlfp_ftol(a);
}

/* integer to float: exact or rounded to nearest, ties to even */
static u32 s_from(u32 s, u32 v)
{
    int e = 158;
    u32 rem;
    if (v == 0)
        return 0;
    while (!(v & SGN)) {
        v <<= 1;
        e--;
    }
    rem = v & 0xFF;
    v >>= 8;
    if (rem > 0x80 || rem == 0x80 && (v & 1)) {
        v++;
        if (v & 0x01000000UL) {
            v >>= 1;
            e++;
        }
    }
    return s | ((u32)e << 23) | (v & MAN);
}

u32 rtlfp_ltof(u32 v)
{
    if (v & SGN)
        return s_from(SGN, -v);
    return s_from(0, v);
}

u32 rtlfp_ultof(u32 v)
{
    return s_from(0, v);
}

u32 rtlfp_itof(u16 v)
{
    if (v & 0x8000)
        return s_from(SGN, (u32)(u16)-v);
    return s_from(0, v);
}

u32 rtlfp_uitof(u16 v)
{
    return s_from(0, v);
}

/* float to double, into r[0..3] (low word first) */
/* The carry the original's FTOI and FTOL leave for the float a (run in
   the emulator with lib905m.lib over every exponent from 100 up, with four
   mantissas and both signs; tools/rtlfp/gen_hflags.py): 0 below 0.5; then
   up to 2^23, for a positive float the last bit of the significand shifted
   out, for a negative one whether the result is non-zero; 1 from 2^23;
   the sign from 2^24 to 2^32.  Above that (an overflow, undefined in C)
   the original's carry follows no rule found yet: the low mantissa bits
   being non-zero is an approximation. */
u16 rtlfp_ftoc(u32 a)
{
    int e = s_exp(a);
    u32 m = (a & MAN) | 0x800000UL;
    int neg = (a & SGN) != 0;
    if (e <= 125)
        return 0;
    if (e <= 149) {
        if (neg)
            return e >= 127;
        return (u16)(m >> (149 - e)) & 1;
    }
    if (e == 150)
        return 1;
    if (e <= 158)
        return neg;
    if (e == 159)
        return (a & MAN) ? 1 : !neg;
    return (a & 0xFFFFUL) != 0;
}

void rtlfp_ftod(u16 *r, u32 a)
{
    int e = s_exp(a);
    u32 hi, lo;
    if (e == 0) {
        hi = a & SGN;
        lo = 0;
    } else if (e == 255) {
        if (a & MAN) {
            hi = 0x7FF10000UL;
        } else {
            hi = (a & SGN) | 0x7FF00000UL;
        }
        lo = 0;
    } else {
        hi = (a & SGN) | ((u32)(e - 127 + 1023) << 20) | ((a & MAN) >> 3);
        lo = a << 29;
    }
    r[0] = (u16)lo;
    r[1] = (u16)(lo >> 16);
    r[2] = (u16)hi;
    r[3] = (u16)(hi >> 16);
}

/* ------------------------------------------------------------ double */

/*
 * A double is passed as a pointer to its four words, low word first (as it
 * lies on the stack); the routines read it into a high and a low long.
 * Mantissas are worked on in 64 bits, hidden bit at the top and 11 guard
 * bits, as a high and a low long.
 */

#define DEXP 0x7FF00000UL
#define DMAN 0x000FFFFFUL

typedef struct { u32 h, l; } dw;

static void d_get(dw *x, const u16 *p)
{
    x->l = ((u32)p[1] << 16) | p[0];
    x->h = ((u32)p[3] << 16) | p[2];
}

static void d_put(u16 *p, u32 h, u32 l)
{
    p[0] = (u16)l;
    p[1] = (u16)(l >> 16);
    p[2] = (u16)h;
    p[3] = (u16)(h >> 16);
}

static int d_exp(const dw *x) { return (int)(x->h >> 20) & 0x7FF; }
static int d_nan(const dw *x) { return (x->h & DEXP) == DEXP && ((x->h & DMAN) || x->l); }
static int d_inf(const dw *x) { return (x->h & DEXP) == DEXP && !(x->h & DMAN) && !x->l; }
/* a zero exponent counts as zero (denormals included) */
static int d_zero(const dw *x) { return (x->h & DEXP) == 0; }

/* the mantissa with its hidden bit, top-aligned in 64 bits */
static void d_man(dw *m, const dw *x)
{
    u32 h = (x->h & DMAN) | 0x00100000UL;
    u32 l = x->l;
    h <<= 11;
    m->h = h | (l >> 21);
    m->l = l << 11;
}

/* |x| < |y| */
static int d_lt(const dw *x, const dw *y)
{
    u32 a = x->h & 0x7FFFFFFFUL, b = y->h & 0x7FFFFFFFUL;
    return a < b || a == b && x->l < y->l;
}

static void d_shl1(dw *m)
{
    m->h <<= 1;
    if (m->l & SGN)
        m->h |= 1;
    m->l <<= 1;
}

/* right by n (1..63), the bits lost ORed into the lowest */
static void d_shr(dw *m, int n)
{
    u32 lost;
    u32 t;
    if (n >= 32) {
        lost = m->l;
        if (n > 32) {
            t = m->h << (64 - n);
            lost |= t;
        }
        m->l = m->h >> (n - 32);
        m->h = 0;
    } else {
        lost = m->l << (32 - n);
        t = m->h << (32 - n);
        m->l >>= n;
        m->l |= t;
        m->h >>= n;
    }
    if (lost)
        m->l |= 1;
}

/*
 * m: 64 bits, top bit set (53 bits and 11 guard bits); rounded to nearest,
 * ties to even.  `zmin`: the lowest exponent kept (0 or 1); below it the
 * result is zero (an exponent of 0 kept is packed as it is).
 */
static void d_pack(u16 *r, u32 s, int e, dw *m, int zmin)
{
    u32 kh = m->h >> 11;
    u32 kl = m->h << 21;
    u16 rem = (u16)m->l & 0x7FF;
    kl |= m->l >> 11;
    if (rem > 0x400 || rem == 0x400 && (kl & 1)) {
        if (++kl == 0)
            kh++;
    }
    if (kh & 0x00200000UL) {
        kl >>= 1;
        if (kh & 1)
            kl |= SGN;
        kh >>= 1;
        e++;
    }
    if (e >= 2047) {
        d_put(r, s | DEXP, 0);
    } else if (e < zmin) {
        d_put(r, s, 0);
    } else {
        d_put(r, s | ((u32)e << 20) | (kh & DMAN), kl);
    }
}

static void d_norm(dw *m, int *e)
{
    while (!(m->h & SGN)) {
        d_shl1(m);
        (*e)--;
    }
}

static void d_add(u16 *r, dw *a, dw *b)
{
    dw ma, mb, t;
    u32 sa, sb, h, l;
    int ea, eb, d;
    if (d_nan(a)) {
        d_put(r, a->h, a->l);
        return;
    }
    if (d_nan(b)) {
        d_put(r, b->h, b->l);
        return;
    }
    if (d_inf(a)) {
        if (d_inf(b) && ((a->h ^ b->h) & SGN))
            d_put(r, (a->h & SGN) | DEXP, 1);
        else
            d_put(r, a->h, a->l);
        return;
    }
    if (d_inf(b)) {
        d_put(r, b->h, b->l);
        return;
    }
    if (d_zero(a) && d_zero(b)) {
        /* a's low 48 bits stay */
        d_put(r, (a->h & b->h & SGN) | (a->h & 0xFFFF), a->l);
        return;
    }
    if (d_zero(a)) {
        d_put(r, b->h, b->l);
        return;
    }
    if (d_zero(b)) {
        d_put(r, a->h, a->l);
        return;
    }
    /* the larger magnitude first */
    if (d_lt(a, b)) {
        t = *a;
        *a = *b;
        *b = t;
    }
    sa = a->h & SGN;
    sb = b->h & SGN;
    ea = d_exp(a);
    eb = d_exp(b);
    d_man(&ma, a);
    d_man(&mb, b);
    /* the gap: from 40 on only its low byte counts, and a low byte under
       40 drops b altogether */
    d = ea - eb;
    if (d >= 40) {
        d &= 0xFF;
        if (d < 40)
            d = 64;
    }
    if (d >= 64) {
        mb.h = 0;
        mb.l = 0;
    } else if (d > 0) {
        d_shr(&mb, d);
    }
    if (sa == sb) {
        l = ma.l + mb.l;
        h = ma.h + mb.h + (l < ma.l);
        if (h < ma.h || h == ma.h && l < ma.l) {
            /* a carry out: one place right, the lost bit kept as sticky */
            ma.l = (l >> 1) | (l & 1);
            if (h & 1)
                ma.l |= SGN;
            ma.h = (h >> 1) | SGN;
            ea++;
        } else {
            ma.l = l;
            ma.h = h;
        }
    } else {
        l = ma.l - mb.l;
        ma.h = ma.h - mb.h - (ma.l < mb.l);
        ma.l = l;
        if (!ma.h && !ma.l) {
            d_put(r, 0, 0);
            return;
        }
    }
    d_norm(&ma, &ea);
    d_pack(r, sa, ea, &ma, 1);
}

void rtlfp_faddl(u16 *r, const u16 *pa, const u16 *pb)
{
    dw a, b;
    d_get(&a, pa);
    d_get(&b, pb);
    d_add(r, &a, &b);
}


/* the 53-bit mantissa as four words, low first */
static void d_limbs(u16 *w, const dw *x)
{
    u32 h = (x->h & DMAN) | 0x00100000UL;
    w[0] = (u16)x->l;
    w[1] = (u16)(x->l >> 16);
    w[2] = (u16)h;
    w[3] = (u16)(h >> 16);
}

void rtlfp_fmull(u16 *r, const u16 *pa, const u16 *pb)
{
    dw a, b, m;
    u16 x[4], y[4], p[8];
    u32 s, t, c;
    int i, j, e;
    d_get(&a, pa);
    d_get(&b, pb);
    if (d_nan(&a)) {
        d_put(r, a.h, a.l);
        return;
    }
    if (d_nan(&b)) {
        d_put(r, b.h, b.l);
        return;
    }
    s = (a.h ^ b.h) & SGN;
    if (d_inf(&a)) {
        if (d_zero(&b))
            d_put(r, (a.h & SGN) | DEXP, 1);
        else
            d_put(r, s | DEXP, 0);
        return;
    }
    if (d_inf(&b)) {
        if (d_zero(&a))
            d_put(r, (b.h & SGN) | DEXP, 1);
        else
            d_put(r, s | DEXP, 0);
        return;
    }
    if (d_zero(&a) || d_zero(&b)) {
        d_put(r, s, 0);
        return;
    }
    d_limbs(x, &a);
    d_limbs(y, &b);
    for (i = 0; i < 8; i++)
        p[i] = 0;
    for (i = 0; i < 4; i++) {
        c = 0;
        for (j = 0; j < 4; j++) {
            t = (u32)x[i] * y[j] + p[i + j] + c;
            p[i + j] = (u16)t;
            c = t >> 16;
        }
        p[i + 4] = (u16)c;
    }
    /* the 106-bit product's bits 42 up, the rest as a sticky bit */
    m.l = ((u32)((p[3] << 6) | (p[2] >> 10))) | ((u32)((p[4] << 6) | (p[3] >> 10)) << 16);
    m.h = ((u32)((p[5] << 6) | (p[4] >> 10))) | ((u32)((p[6] << 6) | (p[5] >> 10)) << 16);
    if (p[0] || p[1] || (p[2] & 0x3FF))
        m.l |= 1;
    e = d_exp(&a) + d_exp(&b) - 1022;
    d_norm(&m, &e);
    d_pack(r, s, e, &m, 0);
}

void rtlfp_fdivl(u16 *r, const u16 *pa, const u16 *pb)
{
    dw a, b, n, d, q;
    u32 s, l;
    int e, i, top;
    d_get(&a, pa);
    d_get(&b, pb);
    if (d_nan(&a) || d_nan(&b)) {
        d_put(r, 0x7FF10000UL, 0);
        return;
    }
    s = (a.h ^ b.h) & SGN;
    if (d_inf(&a)) {
        if (d_inf(&b))
            d_put(r, 0x7FF10000UL, 0);
        else
            d_put(r, s | DEXP, 0);
        return;
    }
    if (d_inf(&b)) {
        d_put(r, s, 0);
        return;
    }
    if (d_zero(&b)) {
        if (d_zero(&a))
            d_put(r, 0x7FF10000UL, 0);
        else
            d_put(r, s | DEXP, 0);
        return;
    }
    if (d_zero(&a)) {
        d_put(r, s, 0);
        return;
    }
    /* q = ma * 2^64 / mb, 65 bits: `top` is bit 64 */
    n.h = (a.h & DMAN) | 0x00100000UL;
    n.l = a.l;
    d.h = (b.h & DMAN) | 0x00100000UL;
    d.l = b.l;
    top = 0;
    if (!d_lt(&n, &d)) {
        top = 1;
        n.h = n.h - d.h - (n.l < d.l);
        n.l -= d.l;
    }
    q.h = 0;
    q.l = 0;
    for (i = 0; i < 64; i++) {
        d_shl1(&n);
        d_shl1(&q);
        if (!d_lt(&n, &d)) {
            l = n.l - d.l;
            n.h = n.h - d.h - (n.l < d.l);
            n.l = l;
            q.l |= 1;
        }
    }
    if (n.h || n.l)
        q.l |= 1;
    e = d_exp(&a) - d_exp(&b) + 1022;
    if (top) {
        q.l = (q.l >> 1) | (q.l & 1);
        if (q.h & 1)
            q.l |= SGN;
        q.h = (q.h >> 1) | SGN;
        e++;
    }
    d_norm(&q, &e);
    d_pack(r, s, e, &q, 0);
}

/*
 * Comparison: the new condition code (NZVC in the low four bits of `ps`,
 * the rest kept).  Both zero (zero exponents): Z, with C as it was.  Signs
 * that differ: only the high words without their signs are compared.
 */
u16 rtlfp_fcmpl(const u16 *pa, const u16 *pb, u16 ps)
{
    dw a, b;
    u16 f;
    int m;
    d_get(&a, pa);
    d_get(&b, pb);
    if (d_zero(&a) && d_zero(&b))
        return (ps & 0xFFF1) | 0x04;
    if ((a.h ^ b.h) & SGN) {
        m = (pa[3] & 0x7FFF) > (pb[3] & 0x7FFF);
        if (a.h & SGN)
            f = m ? 0x01 : 0x0B;
        else
            f = m ? 0x02 : 0x08;
    } else if (a.h == b.h && a.l == b.l) {
        f = 0x04;
    } else if (d_lt(&a, &b) != ((a.h & SGN) != 0)) {
        f = 0x09;
    } else {
        f = 0x00;
    }
    return (ps & 0xFFF0) | f;
}

/* FTESTL: the flags of a one-place left shift of the top word, V cleared;
 * a top word of zero without its sign gives Z alone */
u16 rtlfp_ftestl(const u16 *pa, u16 ps)
{
    u16 h = pa[3];
    u16 f = 0;
    if (!(h & 0x7FFF))
        return (ps & 0xFFF0) | 0x04;
    if (h & 0x4000)
        f |= 0x08;
    if (h & 0x8000)
        f |= 0x01;
    return (ps & 0xFFF0) | f;
}

/* double to long: the mantissa moved to the units place, then cut to 32
 * bits; zero below 1 */
u32 rtlfp_dtol(const u16 *pa)
{
    dw a;
    int e, sh;
    u32 v, s;
    d_get(&a, pa);
    s = a.h & SGN;
    e = d_exp(&a);
    if (e < 1023)
        return 0;
    sh = e - 1075;
    if (sh >= 32) {
        v = 0;
    } else if (sh >= 0) {
        v = a.l << sh;
    } else {
        /* the 53-bit mantissa right by 1..52 */
        a.h = (a.h & DMAN) | 0x00100000UL;
        sh = -sh;
        if (sh >= 32)
            v = a.h >> (sh - 32);
        else
        {
            v = a.h << (32 - sh);
            v |= a.l >> sh;
        }
    }
    if (s)
        v = -v;
    return v;
}

u16 rtlfp_dtoi(const u16 *pa)
{
    return (u16)rtlfp_dtol(pa);
}

/* double to float: rounded to nearest, ties to even; any NaN gives
 * 7F810000 */
u32 rtlfp_dtof(const u16 *pa)
{
    dw a;
    int e;
    u32 s, keep, rem;
    d_get(&a, pa);
    s = a.h & SGN;
    e = d_exp(&a);
    if (e == 2047)
        return d_nan(&a) ? 0x7F810000UL : s | EXP;
    if (e == 0)
        return s;
    e -= 1023 - 127;
    keep = ((a.h & DMAN) | 0x00100000UL) << 3;
    keep |= a.l >> 29;
    rem = a.l & 0x1FFFFFFFUL;
    if (rem > 0x10000000UL || rem == 0x10000000UL && (keep & 1))
        keep++;
    if (keep & 0x01000000UL) {
        keep >>= 1;
        e++;
    }
    if (e >= 255)
        return s | EXP;
    if (e <= 0)
        return s;
    return s | ((u32)e << 23) | (keep & MAN);
}

/* integer to double: exact */
/* The carry the original's ITOD and LTOD leave (run in the emulator with
   lib905m.lib, tools/rtlfp/gen_hflags.py): for zero, the carry they were
   called with (2 here: the stub gives it back); otherwise bit 10 of the
   value shifted up until bit 31 is set, the first bit shifted out below
   the double's high long. */
static u16 d_from(u16 *r, u32 s, u32 v)
{
    int e = 1023 + 31;
    u32 h;
    if (v == 0) {
        d_put(r, 0, 0);
        return 2;
    }
    while (!(v & SGN)) {
        v <<= 1;
        e--;
    }
    h = (v >> 11) & DMAN;
    h |= s | ((u32)e << 20);
    d_put(r, h, v << 21);
    return (u16)(v >> 10) & 1;
}

u16 rtlfp_ltod(u16 *r, u32 v)
{
    if (v & SGN)
        return d_from(r, SGN, -v);
    return d_from(r, 0, v);
}

u16 rtlfp_ultod(u16 *r, u32 v)
{
    return d_from(r, 0, v);
}

u16 rtlfp_itod(u16 *r, u16 v)
{
    if (v & 0x8000)
        return d_from(r, SGN, (u32)(u16)-v);
    return d_from(r, 0, v);
}

u16 rtlfp_uitod(u16 *r, u16 v)
{
    return d_from(r, 0, v);
}
