/* _matan: atan for atan, atan2, asin and acos (_math.h), as hi + lo.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * atan a = atan c + atan t, c the nearest quarter to a and
 * t = (a - c)/(1 + ac), |t| <= 1/8; then the Taylor series to t^21. */
#include "_math.h"

/* atan(j/4), j = 0 ... 4, as hi, lo */
static const double ac[] = {
    0.0, 0.0,
    0.24497866312686414, 1.0698755618734451e-17,
    0.4636476090008061, 2.2698777452961687e-17,
    0.6435011087932844, 1.5834785051444286e-17,
    0.7853981633974483, 3.061616997868383e-17
};

double _matan(double a, double al, double *lo)
{
    int j;
    double c, t, tl, p, pl, d, dl, z, h, e;

    j = (int)(a * 4.0 + 0.5);
    if (j == 0) {
        t = a;
        tl = al;
    } else {
        c = (double)j * 0.25;
        p = _m2mul(a, c, &pl);
        d = _m2sum(1.0, p, &dl);
        t = _mdiv(a - c, 0.0, d, dl + pl, &tl);
        tl += al * (1.0 + c * c) / (d * d);
    }
    z = t * t;
    p = 0.047619047619047616;
    p = p * z - 0.05263157894736842;
    p = p * z + 0.058823529411764705;
    p = p * z - 0.06666666666666667;
    p = p * z + 0.07692307692307693;
    p = p * z - 0.09090909090909091;
    p = p * z + 0.1111111111111111;
    p = p * z - 0.14285714285714285;
    p = p * z + 0.2;
    p = p * z - 0.3333333333333333;
    j *= 2;
    h = _m2sum(ac[j], t, &e);
    e += ac[j + 1] + (t * z * p + tl);
    return _m2sum(h, e, lo);
}
