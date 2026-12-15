/* _mdd: the small internal routines of math.h's functions (_math.h).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT */
#include "_math.h"

double _mdom(double x, int how)
{
    union _dbl u;

    errno = EDOM;
    u.d = x;
    if (how == _MDOM_LOW)
        u.w[3] = 0x7FF8;
    else if (how == _MDOM_OR)
        u.w[3] |= 0x7FF8;
    else {
        u.w[3] = how == _MDOM_SIGN ? (u.w[3] & 0x8000) | 0x7FF8 : 0x7FF8;
        u.w[2] = 0;
        u.w[1] = 0;
        u.w[0] = 0;
    }
    return u.d;
}

double _mrange(int neg, int big)
{
    errno = ERANGE;
    if (big)
        return neg ? _mneg(HUGE_VAL) : HUGE_VAL;
    return neg ? _mneg(0.0) : 0.0;
}

double _mneg(double x)
{
    union _dbl u;

    u.d = x;
    u.w[3] ^= 0x8000;
    return u.d;
}

double _mzero(double x)
{
    union _dbl u;

    u.d = x;
    if (_DEXP(u) == 0) {
        u.w[3] &= 0x8000;
        u.w[2] = 0;
        u.w[1] = 0;
        u.w[0] = 0;
    }
    return u.d;
}

double _mint(double x)
{
    union _dbl u;
    int n, i;

    u.d = x;
    n = 1075 - _DEXP(u);                /* the fraction bits below the point */
    if (n <= 0)
        return x;
    if (n > 52) {
        u.w[3] &= 0x8000;
        u.w[2] = 0;
        u.w[1] = 0;
        u.w[0] = 0;
        return u.d;
    }
    for (i = 0; n > 0; i++, n -= 16)
        u.w[i] &= n >= 16 ? 0 : ~((1U << n) - 1);
    return u.d;
}

double _mscale(double x, int k)
{
    union _dbl u;
    int e;

    u.d = x;
    e = _DEXP(u);
    if (e == 0 || e == 0x7FF)
        return x;
    e += k;
    if (e >= 0x7FF)
        return _mrange(_DSIGN(u), 1);
    if (e <= 0)
        return _mrange(_DSIGN(u), 0);
    u.w[3] = (u.w[3] & 0x800F) | (unsigned int)e << 4;
    return u.d;
}

double _m2sum(double a, double b, double *lo)
{
    double s, bb;

    s = a + b;
    bb = s - a;
    *lo = (a - (s - bb)) + (b - bb);
    return s;
}

/* Dekker: a = hi + *lo, each half 26 bits */
static double split(double a, double *lo)
{
    double c, hi;

    c = 134217729.0 * a;
    hi = c - (c - a);
    *lo = a - hi;
    return hi;
}

double _m2mul(double a, double b, double *lo)
{
    union _dbl u;
    double p, ah, al, bh, bl;

    p = a * b;
    *lo = 0.0;
    /* splitting would overflow, or the partial products under- or overflow */
    u.d = a;
    if (_DEXP(u) > 0x7C0)
        return p;
    u.d = b;
    if (_DEXP(u) > 0x7C0)
        return p;
    u.d = p;
    if (_DEXP(u) < 0x080 || _DEXP(u) > 0x7F0)
        return p;
    ah = split(a, &al);
    bh = split(b, &bl);
    *lo = ((ah * bh - p) + ah * bl + al * bh) + al * bl;
    return p;
}

double _mdsub(double ah, double al, double bh, double bl, double *lo)
{
    double s, e;

    s = _m2sum(ah, 0.0 - bh, &e);
    e += al - bl;
    return _m2sum(s, e, lo);
}

double _mdiv(double n, double nl, double d, double dl, double *lo)
{
    union _dbl u;
    double q, p, pl;

    q = n / d;
    /* near DBL_MIN the remainder is lost to the flush to zero */
    u.d = n;
    if (_DEXP(u) < 0x080) {
        *lo = 0.0;
        return q;
    }
    p = _m2mul(q, d, &pl);
    *lo = (((n - p) - pl) + nl - q * dl) / d;
    return q;
}
