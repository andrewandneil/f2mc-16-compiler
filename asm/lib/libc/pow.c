/* pow: power (C90 7.5.5.1).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * e^(y log x), with log x and the product carried as hi + lo.  The special
 * cases are Softune's: a NaN counts as an infinity of its sign; x**0 is 1
 * except for x 0, denormal, infinite or NaN (domain error); 1**y is 1;
 * 0**y is x's 0 for y > 0 and a domain error for y < 0; a negative x
 * needs a finite integer y.  Overflow and underflow are as exp's. */
#include "_math.h"

double pow(double x, double y)
{
    union _dbl u;
    int ex, ey, sx, sy, yint, odd, flow;
    double t, h, l, p, pl;

    u.d = x;
    ex = _DEXP(u);
    sx = _DSIGN(u) != 0;
    u.d = y;
    ey = _DEXP(u);
    sy = _DSIGN(u) != 0;
    if (ey == 0) {
        if (ex == 0 || ex == 0x7FF)
            return _mdom(x, _MDOM_PLAIN);
        return 1.0;
    }
    if (ex != 0x7FF && x == 1.0)
        return 1.0;
    if (ex == 0) {
        if (sy)
            return _mdom(x, _MDOM_PLAIN);
        return sx ? _mneg(0.0) : 0.0;
    }
    yint = odd = 0;
    if (ey != 0x7FF && ey >= 1023) {
        yint = _mint(y) == y;
        if (yint && ey < 1076) {
            t = y * 0.5;
            odd = _mint(t) != t;
        }
    }
    if (ex == 0x7FF) {
        if (!sx)
            return sy ? 0.0 : HUGE_VAL;
        if (!yint)
            return _mdom(x, _MDOM_PLAIN);
        t = sy ? 0.0 : HUGE_VAL;
        return odd ? _mneg(t) : t;
    }
    if (ey == 0x7FF) {
        if (sx)
            return _mdom(x, _MDOM_PLAIN);
        if ((fabs(x) > 1.0) != sy)
            return HUGE_VAL;
        return 0.0;
    }
    if (sx && !yint)
        return _mdom(x, _MDOM_PLAIN);
    h = _mlog(fabs(x), &l);
    p = _m2mul(y, h, &pl);
    p = _m2sum(p, pl + y * l, &pl);
    t = _mexp(p, pl, &flow);
    if (flow)
        t = _mrange(0, flow > 0);
    return sx && odd ? _mneg(t) : t;
}
