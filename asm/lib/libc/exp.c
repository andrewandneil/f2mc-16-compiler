/* exp: exponential (C90 7.5.4.1).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: overflow from x = 709.782712893384, the double nearest
 * log DBL_MAX, and a result below DBL_MIN is 0, both with ERANGE; an
 * infinity or a NaN gives inf, 0 or the NaN without an error. */
#include "_math.h"

double exp(double x)
{
    union _dbl u;
    double r;
    int flow;

    u.d = x;
    if (_DEXP(u) == 0x7FF) {
        if (_DSIGN(u) && !(u.w[3] & 0x000F) && !u.w[2] && !u.w[1] && !u.w[0])
            return 0.0;
        return x;
    }
    if (_DEXP(u) == 0)
        return 1.0;
    r = _mexp(x, 0.0, &flow);
    if (flow)
        errno = ERANGE;
    return r;
}
