/* sinh: hyperbolic sine (C90 7.5.3.2).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * The Taylor series below |x| = 1, (e^x - e^-x)/2 above.  As Softune:
 * overflow where exp overflows, from |x| = 709.782712893384. */
#include "_math.h"

/* 1/21! ... 1/5!, 1/3! */
static const double sc[] = {
    1.9572941063391263e-20, 8.22063524662433e-18, 2.8114572543455206e-15,
    7.647163731819816e-13, 1.6059043836821613e-10, 2.505210838544172e-08,
    2.7557319223985893e-06, 0.0001984126984126984, 0.008333333333333333,
    0.16666666666666666
};

double sinh(double x)
{
    union _dbl u;
    double a, z, p;
    int i;

    u.d = x;
    if (_DEXP(u) == 0 || _DEXP(u) == 0x7FF)
        return _mzero(x);
    a = fabs(x);
    if (a < 1.0) {
        z = x * x;
        p = sc[0];
        for (i = 1; i < 10; i++)
            p = p * z + sc[i];
        return x + x * z * p;
    }
    p = _mexp(a, 0.0, &i);
    if (i > 0)
        return _mrange(_DSIGN(u), 1);
    p = 0.5 * p - 0.5 / p;
    return _DSIGN(u) ? _mneg(p) : p;
}
