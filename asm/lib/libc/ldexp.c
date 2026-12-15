/* ldexp: x times a power of 2 (C90 7.5.4.3).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: a denormal, an infinity or a NaN is returned as it is, a
 * result below DBL_MIN is 0 with ERANGE, and the new exponent is a 16-bit
 * sum (with exp 32767 the sum wraps round, and the result is 0). */
#include "_math.h"

double ldexp(double x, int exp)
{
    union _dbl u;
    int e;

    u.d = x;
    e = _DEXP(u);
    if (e == 0 || e == 0x7FF)
        return x;
    e = (int)((unsigned int)e + (unsigned int)exp);
    if (e >= 0x7FF)
        return _mrange(_DSIGN(u), 1);
    if (e <= 0)
        return _mrange(_DSIGN(u), 0);
    u.w[3] = (u.w[3] & 0x800F) | (unsigned int)e << 4;
    return u.d;
}
