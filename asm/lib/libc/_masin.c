/* _masin: what asin and acos share.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * asin a = atan(a / c), acos a = atan(c / a), c = sqrt(1 - a^2), with
 * the smaller over the larger and pi/2 - atan otherwise; 1 - a^2 and c
 * as hi + lo.  The result is the angle for a >= 0, as hi + lo. */
#include "_math.h"

double _masin(double a, int cos, double *lo)
{
    double w, wl, b, bl, c, cl, p, pl, q, ql, h, l, n, d;

    if (a >= 0.5) {
        b = _m2sum(1.0, a, &bl);
        w = 1.0 - a;
        bl *= w;
        w = _m2mul(w, b, &wl);
        wl += bl;
    } else {
        p = _m2mul(a, a, &pl);
        w = _m2sum(1.0, 0.0 - p, &wl);
        wl -= pl;
    }
    c = sqrt(w);
    cl = 0.0;
    if (c != 0.0) {
        p = _m2mul(c, c, &pl);
        cl = (((w - p) - pl) + wl) / (c + c);
    }
    /* the angle whose sine is a: opposite a, adjacent c */
    if (cos) {
        n = a;
        a = c;
        c = n;
        d = cl;
        cl = 0.0;
    } else
        d = 0.0;
    /* atan((a + d) / (c + cl)) */
    if (a <= c) {
        q = _mdiv(a, d, c, cl, &ql);
        h = _matan(q, ql, &l);
    } else {
        q = _mdiv(c, cl, a, d, &ql);
        h = _matan(q, ql, &l);
        h = _mdsub(_PIO2H, _PIO2L, h, l, &l);
    }
    *lo = l;
    return h;
}
