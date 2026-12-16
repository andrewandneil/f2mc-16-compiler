/* frexp: fraction and power of 2 (C90 7.5.4.2).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: an infinity or NaN is a domain error, *exp is left as it is;
 * a denormal is returned as it is, with *exp 0. */
#include "_math.h"

double frexp(double x, int *exp)
{
    union _dbl u;
    int e;

    u.d = x;
    e = _DEXP(u);
    if (e == 0x7FF)
        return _mdom(x, _MDOM_OR);
    if (e == 0) {
        *exp = 0;
        return x;
    }
    *exp = e - 1022;
    u.w[3] = (u.w[3] & 0x800F) | 0x3FE0;
    return u.d;
}
