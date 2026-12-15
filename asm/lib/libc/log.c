/* log: natural logarithm (C90 7.5.4.4).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: 0 or a denormal gives -HUGE_VAL with ERANGE; a negative x is a
 * domain error; +inf and NaN are returned as they are. */
#include "_math.h"

double _mlogarg(double x, int *done)
{
    union _dbl u;

    *done = 1;
    u.d = x;
    if (_DEXP(u) == 0)
        return _mrange(1, 1);
    if (_DEXP(u) == 0x7FF) {
        if (_DSIGN(u) && !(u.w[3] & 0x000F) && !u.w[2] && !u.w[1] && !u.w[0])
            return _mdom(x, _MDOM_OR);
        return x;
    }
    if (_DSIGN(u))
        return _mdom(x, _MDOM_LOW);
    *done = 0;
    return x;
}

double log(double x)
{
    double lo;
    int done;

    x = _mlogarg(x, &done);
    if (done)
        return x;
    return _mlog(x, &lo);
}
