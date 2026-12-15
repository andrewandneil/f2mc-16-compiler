/* fabs: absolute value (C90 7.5.6.2).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT */
#include "_math.h"

double fabs(double x)
{
    union _dbl u;

    u.d = x;
    u.w[3] &= 0x7FFF;
    return u.d;
}
