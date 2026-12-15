/* sin: sine (C90 7.5.2.6).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: 0 from |x| = 2^52 on, an infinity or NaN is a domain error. */
#include "_math.h"

double sin(double x)
{
    union _dbl u;
    double r, rl;

    u.d = x;
    if (_DEXP(u) == 0x7FF)
        return _mdom(x, _MDOM_PLAIN);
    if (_DEXP(u) == 0)
        return _mzero(x);
    if (_DEXP(u) >= 1075)
        return 0.0;
    if (_DEXP(u) < 1023 - 27)
        return x;
    switch (_mrem(x, &r, &rl)) {
    case 0:
        return _msin(r, rl);
    case 1:
        return _mcos(r, rl);
    case 2:
        return _mneg(_msin(r, rl));
    default:
        return _mneg(_mcos(r, rl));
    }
}
