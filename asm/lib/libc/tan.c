/* tan: tangent (C90 7.5.2.7).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: 0 from |x| = 2^52 on, an infinity or NaN is a domain error,
 * and tan(-0) is +0. */
#include "_math.h"

double tan(double x)
{
    union _dbl u;
    double r, rl;

    u.d = x;
    if (_DEXP(u) == 0x7FF)
        return _mdom(x, _MDOM_OR);
    if (_DEXP(u) == 0 || _DEXP(u) >= 1075)
        return 0.0;
    if (_DEXP(u) < 1023 - 27)
        return x;
    if (_mrem(x, &r, &rl) & 1)
        return _mneg(_mcos(r, rl) / _msin(r, rl));
    return _msin(r, rl) / _mcos(r, rl);
}
