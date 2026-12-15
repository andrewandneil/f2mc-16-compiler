/* sqrt: square root (C90 7.5.5.2).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * Newton's method, then the last bit set by the exact square of the result,
 * so the result is correctly rounded (Softune's is not always).  As
 * Softune: a negative x, -inf included, is a domain error, -0 and a denormal give a zero
 * with their sign, +inf and NaN are returned as they are. */
#include "_math.h"

#define ULP 2.220446049250313e-16       /* 2^-52 */

double sqrt(double x)
{
    union _dbl u;
    int k, i;
    double m, y, p, pl, d, t;

    u.d = x;
    k = _DEXP(u);
    if (k == 0)
        return _mzero(x);
    if (_DSIGN(u))
        return _mdom(x, _MDOM_LOW);
    if (k == 0x7FF)
        return x;
    /* x = 2^2k m, 1 <= m < 4 */
    k -= 1023;
    i = k & 1;
    k = (k - i) / 2;
    u.w[3] = (u.w[3] & 0x000F) | (i ? 0x4000 : 0x3FF0);
    m = u.d;
    y = (m + 2.0) * 0.3333333333333333;
    for (i = 0; i < 5; i++)
        y = 0.5 * (y + m / y);
    /* round to nearest: m against (y +- ulp/2)^2 */
    p = _m2mul(y, y, &pl);
    d = (m - p) - pl;
    t = ULP * ULP * 0.25;
    if (d > y * ULP + t)
        y += ULP;
    else if (d < t - y * ULP)
        y -= ULP;
    return _mscale(y, k);
}
