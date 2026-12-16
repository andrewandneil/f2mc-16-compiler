/* atan: arctangent (C90 7.5.2.3).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: a NaN gives pi/2 with its sign, as an infinity does. */
#include "_math.h"

double atan(double x)
{
    union _dbl u;
    double a, q, ql, h, l;

    u.d = x;
    if (_DEXP(u) == 0)
        return _mzero(x);
    if (_DEXP(u) == 0x7FF)
        h = _PIO2H;
    else {
        a = fabs(x);
        if (a <= 1.0) {
            h = _matan(a, 0.0, &l);
        } else {
            q = _mdiv(1.0, 0.0, a, 0.0, &ql);
            h = _matan(q, ql, &l);
            h = _mdsub(_PIO2H, _PIO2L, h, l, &l);
        }
    }
    return _DSIGN(u) ? _mneg(h) : h;
}
