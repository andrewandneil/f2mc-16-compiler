/* _mlog: log x for log, log10 and pow (_math.h), as hi + lo.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * x = 2^k m with 0.75 <= m < 1.5; c = j/16 the nearest sixteenth to m;
 * log m = log c + 2 atanh s with s = (m - c)/(m + c), |s| < 1/48. */
#include "_math.h"

#define LN2HI 0.6931471805592082        /* 40 bits: k LN2HI is exact */
#define LN2LO 7.371002565167799e-13

/* log(j/16), j = 12 ... 24, as hi, lo */
static const double lc[] = {
    -0.2876820724517809, -2.607160616442564e-17,
    -0.2076393647782445, -1.2053243216686129e-17,
    -0.13353139262452263, 3.664457663660085e-18,
    -0.06453852113757118, 6.470486661692933e-18,
    0.0, 0.0,
    0.06062462181643484, 2.6424025938726934e-18,
    0.11778303565638346, -1.1971685747593677e-18,
    0.17185025692665923, -6.0224538210113705e-18,
    0.22314355131420976, -9.091270597324799e-18,
    0.27193371548364176, 7.83319637697442e-19,
    0.3184537311185346, 2.7114779367326236e-17,
    0.3629054936893685, -2.1492361455310972e-17,
    0.4054651081081644, -2.8811380259626426e-18,
};

double _mlog(double x, double *lo)
{
    union _dbl u;
    int k, j;
    double m, c, s, sl, dh, dl, z, t, h, e1, e2, kd;

    u.d = x;
    k = _DEXP(u) - 1023;
    u.w[3] = (u.w[3] & 0x000F) | 0x3FF0;
    m = u.d;
    if (m >= 1.5) {
        m *= 0.5;
        k++;
    }
    j = (int)(m * 16.0 + 0.5);
    c = (double)j * 0.0625;
    dh = _m2sum(m, c, &dl);
    s = _mdiv(m - c, 0.0, dh, dl, &sl);
    z = s * s;
    /* 2 atanh s = 2s + 2s^3/3 + ... */
    t = s * z * (0.6666666666666666 + z * (0.4 + z * (0.2857142857142857
        + z * (0.2222222222222222 + z * 0.18181818181818182))));
    kd = (double)k;
    j = (j - 12) * 2;
    h = _m2sum(kd * LN2HI, lc[j], &e1);
    h = _m2sum(h, s + s, &e2);
    t = e1 + e2 + (kd * LN2LO + lc[j + 1] + (sl + sl) + t);
    return _m2sum(h, t, lo);
}
