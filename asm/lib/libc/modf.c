/* modf: fraction and integer parts (C90 7.5.4.6).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: an infinity or NaN is returned as the fraction with 0 as the
 * integer part, a denormal is returned as it is, and a zero fraction is +0. */
#include "_math.h"

double modf(double x, double *ip)
{
    union _dbl u;
    int e;
    double t;

    u.d = x;
    e = _DEXP(u);
    if (e == 0x7FF || e < 1023) {
        *ip = 0.0;
        return x;
    }
    if (e >= 1075) {
        *ip = x;
        return 0.0;
    }
    t = _mint(x);
    *ip = t;
    return x - t;
}
