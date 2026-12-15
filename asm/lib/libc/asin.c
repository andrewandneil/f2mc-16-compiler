/* asin: arcsine (C90 7.5.2.2).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: |x| > 1, an infinity or a NaN is a domain error. */
#include "_math.h"

extern double _masin(double a, int cos, double *lo);

double asin(double x)
{
    union _dbl u;
    double a, h, l;

    u.d = x;
    if (_DEXP(u) == 0)
        return _mzero(x);
    a = fabs(x);
    if (_DEXP(u) == 0x7FF || a > 1.0)
        return _mdom(x, _MDOM_OR);
    h = _masin(a, 0, &l);
    h += l;
    return _DSIGN(u) ? _mneg(h) : h;
}
