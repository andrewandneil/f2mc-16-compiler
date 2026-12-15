/* atan2: arctangent of y/x (C90 7.5.2.4).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: a NaN counts as +inf; a zero or denormal x with a zero or
 * denormal y, or two infinities, is a domain error, the NaN with x's sign. */
#include "_math.h"

double atan2(double y, double x)
{
    union _dbl u;
    int ex, ey, sx, sy;
    double ax, ay, q, ql, h, l;

    u.d = x;
    ex = _DEXP(u);
    sx = _DSIGN(u);
    u.d = y;
    ey = _DEXP(u);
    sy = _DSIGN(u);
    if (ex == 0 || ey == 0x7FF) {
        if (ey == 0 || ex == 0x7FF)
            return _mdom(x, _MDOM_SIGN);
        h = _PIO2H;
    } else if (ex == 0x7FF || ey == 0)
        h = sx ? _PIH : 0.0;
    else {
        ax = fabs(x);
        ay = fabs(y);
        if (ay <= ax) {
            q = _mdiv(ay, 0.0, ax, 0.0, &ql);
            h = _matan(q, ql, &l);
        } else {
            q = _mdiv(ax, 0.0, ay, 0.0, &ql);
            h = _matan(q, ql, &l);
            h = _mdsub(_PIO2H, _PIO2L, h, l, &l);
        }
        if (sx)
            h = _mdsub(_PIH, _PIL, h, l, &l);
        else
            h += l;
    }
    return sy ? _mneg(h) : h;
}
