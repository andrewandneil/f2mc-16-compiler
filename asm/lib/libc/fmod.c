/* fmod: remainder (C90 7.5.6.4).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * As Softune: (x/y - (int)(x/y)) * y, x itself when |x/y| < 1, and 0
 * when x/y is 2^52 or more.  y = 0 or an infinite or NaN x is a domain
 * error; an infinite or NaN y, or a zero or denormal x, gives x. */
#include "_math.h"

double fmod(double x, double y)
{
    union _dbl u;
    double q;

    u.d = y;
    if (_DEXP(u) == 0)
        return _mdom(x, _MDOM_LOW);
    u.d = x;
    if (_DEXP(u) == 0x7FF)
        return _mdom(x, _MDOM_LOW);
    if (_DEXP(u) == 0)
        return x;
    u.d = y;
    if (_DEXP(u) == 0x7FF)
        return x;
    q = x / y;
    u.d = q;
    if (_DEXP(u) >= 1075)
        return 0.0;
    if (_DEXP(u) < 1023)
        return x;
    return (q - _mint(q)) * y;
}
