/* log10: base-10 logarithm (C90 7.5.4.5).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * The special values as for log. */
#include "_math.h"

extern double _mlogarg(double x, int *done);

#define IVLN10H 0.4342944819032518      /* 1/ln 10 = IVLN10H + IVLN10L */
#define IVLN10L 1.098319650216765e-17

double log10(double x)
{
    double h, l, p, pl;
    int done;

    x = _mlogarg(x, &done);
    if (done)
        return x;
    h = _mlog(x, &l);
    p = _m2mul(h, IVLN10H, &pl);
    return p + (pl + (h * IVLN10L + l * IVLN10H));
}
