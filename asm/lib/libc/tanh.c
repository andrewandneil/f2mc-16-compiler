/* tanh: hyperbolic tangent (C90 7.5.3.3).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * (e^2x - 1)/(e^2x + 1).  As Softune: tanh(-0) is +0, and a NaN gives 1
 * with its sign, as an infinity does. */
#include "_math.h"

double tanh(double x)
{
    union _dbl u;
    double t;

    u.d = x;
    if (_DEXP(u) == 0)
        return 0.0;
    if (_DEXP(u) == 0x7FF || fabs(x) >= 22.0)
        t = 1.0;
    else {
        t = _mexpm1(2.0 * fabs(x));
        t = t / (t + 2.0);
    }
    return _DSIGN(u) ? _mneg(t) : t;
}
