/* ceil: smallest integer not less than x (C90 7.5.6.1).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: a denormal gives 0, and the result is never -0. */
#include "_math.h"

double ceil(double x)
{
    union _dbl u;
    double t;

    u.d = x;
    if (_DEXP(u) == 0)
        return 0.0;
    t = _mint(x);
    if (!_DSIGN(u) && t != x)
        t += 1.0;
    if (t == 0.0)
        return 0.0;
    return t;
}
