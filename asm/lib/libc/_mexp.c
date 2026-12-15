/* _mexp: e^x for exp, cosh, sinh, tanh and pow (_math.h).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * x = n ln2 + r with |r| <= ln2/2 (Cody and Waite: n ln2hi is exact), then
 * the Taylor series of e^r to r^14, then the power of 2. */
#include "_math.h"

#define LN2HI 0.6931471805592082        /* 40 bits */
#define LN2LO 7.371002565167799e-13

/* 1/14! ... 1/3!, 1/2! */
static const double ec[] = {
    1.1470745597729725e-11, 1.6059043836821613e-10, 2.08767569878681e-09,
    2.505210838544172e-08, 2.755731922398589e-07, 2.7557319223985893e-06,
    2.48015873015873e-05, 0.0001984126984126984, 0.001388888888888889,
    0.008333333333333333, 0.041666666666666664, 0.16666666666666666, 0.5
};

double _mexp(double x, double xl, int *flow)
{
    double k, r, rl, p;
    int n, i;

    *flow = 0;
    if (x >= _OVL) {
        *flow = 1;
        return HUGE_VAL;
    }
    if (x < -746.0) {
        *flow = -1;
        return 0.0;
    }
    k = x * 1.4426950408889634;
    n = (int)(k < 0.0 ? k - 0.5 : k + 0.5);
    k = (double)n;
    r = _m2sum(x - k * LN2HI, xl - k * LN2LO, &rl);
    p = ec[0];
    for (i = 1; i < 13; i++)
        p = p * r + ec[i];
    /* e^(r + rl) = 1 + r + r^2 p + rl (1 + r) */
    p = 1.0 + (r + (r * r * p + rl * (1.0 + r)));
    p = _mscale(p, n);
    if (p == 0.0)
        *flow = -1;
    else if (p > 1.7976931348623157e308)
        *flow = 1;
    return p;
}

/* 1/20! ... 1/3!, 1/2! */
static const double mc[] = {
    4.110317623312165e-19, 8.22063524662433e-18, 1.5619206968586225e-16,
    2.8114572543455206e-15, 4.779477332387385e-14, 7.647163731819816e-13,
    1.1470745597729725e-11, 1.6059043836821613e-10, 2.08767569878681e-09,
    2.505210838544172e-08, 2.755731922398589e-07, 2.7557319223985893e-06,
    2.48015873015873e-05, 0.0001984126984126984, 0.001388888888888889,
    0.008333333333333333, 0.041666666666666664, 0.16666666666666666, 0.5
};

double _mexpm1(double x)
{
    double p;
    int i;

    if (x > 1.0 || x < -1.0) {
        p = _mexp(x, 0.0, &i);
        return p - 1.0;
    }
    p = mc[0];
    for (i = 1; i < 19; i++)
        p = p * x + mc[i];
    return x + x * x * p;
}
