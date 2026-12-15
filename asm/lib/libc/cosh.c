/* cosh: hyperbolic cosine (C90 7.5.3.1).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: overflow where exp overflows, from |x| = 709.782712893384. */
#include "_math.h"

double cosh(double x)
{
    union _dbl u;
    double p;
    int flow;

    u.d = x;
    if (_DEXP(u) == 0x7FF)
        return fabs(x);
    if (_DEXP(u) == 0)
        return 1.0;
    p = _mexp(fabs(x), 0.0, &flow);
    if (flow > 0)
        return _mrange(0, 1);
    return 0.5 * p + 0.5 / p;
}
