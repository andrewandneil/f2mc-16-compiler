/* _mtrig: argument reduction and the kernels of sin, cos and tan (_math.h).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * x - n pi/2 with pi/2 in four doubles (212 bits) and exact products, so
 * the reduction holds to |x| < 2^52, where Softune stops; then the Taylor
 * series of sin and cos to r^19 and r^20. */
#include "_math.h"

#define P1 1.5707963267948966
#define P2 6.123233995736766e-17
#define P3 -1.4973849048591698e-33
#define P4 5.562271104316826e-50

int _mrem(double x, double *r, double *rl)
{
    double k, s, h, l, e, t;

    if (fabs(x) <= 0.7853981633974483) {
        *r = x;
        *rl = 0.0;
        return 0;
    }
    k = _mint(x * 0.6366197723675814 + (x < 0.0 ? -0.5 : 0.5));
    h = _m2mul(k, P1, &l);
    s = x - h;
    s = _m2sum(s, 0.0 - l, &e);
    h = _m2mul(k, P2, &l);
    s = _m2sum(s, 0.0 - h, &t);
    e = (e + t) - l - k * P3 - k * P4;
    *r = _m2sum(s, e, rl);
    return (int)(k - 4.0 * _mint(k * 0.25)) & 3;
}


double _msin(double r, double rl)
{
    double z, p;

    z = r * r;
    p = 8.22063524662433e-18;
    p = p * z - 2.8114572543455206e-15;
    p = p * z + 7.647163731819816e-13;
    p = p * z - 1.6059043836821613e-10;
    p = p * z + 2.505210838544172e-08;
    p = p * z - 2.7557319223985893e-06;
    p = p * z + 0.0001984126984126984;
    p = p * z - 0.008333333333333333;
    p = p * z + 0.16666666666666666;
    /* sin r = r - r^3 p */
    return r + (rl - r * z * p);
}

double _mcos(double r, double rl)
{
    double z, zl, hz, w, p;

    z = _m2mul(r, r, &zl);
    p = 4.110317623312165e-19;
    p = p * z - 1.5619206968586225e-16;
    p = p * z + 4.779477332387385e-14;
    p = p * z - 1.1470745597729725e-11;
    p = p * z + 2.08767569878681e-09;
    p = p * z - 2.755731922398589e-07;
    p = p * z + 2.48015873015873e-05;
    p = p * z - 0.001388888888888889;
    p = p * z + 0.041666666666666664;
    /* cos r = 1 - r^2/2 + r^4 p */
    hz = 0.5 * z;
    w = 1.0 - hz;
    return w + (((1.0 - w) - hz) + (z * z * p - 0.5 * zl - r * rl));
}
