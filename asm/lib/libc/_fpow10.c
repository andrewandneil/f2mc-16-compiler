/* _fpow10: 10 to a power, for the floating-point conversions.
 * SPDX-License-Identifier: MIT
 *
 * The product of the powers 10^(2^i) that make up k, taken from the low
 * bit up, as the original library's printf scales (asm/LIB-NOTES.md,
 * "Floating point"). k is 0 to 511; beyond 308 the result is infinite.
 * strtod multiplies by the same powers, and their reciprocals, one by one. */
#include "_float.h"

const double _fpos[9] = {
    1e1, 1e2, 1e4, 1e8, 1e16, 1e32, 1e64, 1e128, 1e256
};
const double _fneg[9] = {
    1e-1, 1e-2, 1e-4, 1e-8, 1e-16, 1e-32, 1e-64, 1e-128, 1e-256
};

double _fpow10(int k)
{
    double p = 1.0;
    int i;

    for (i = 0; k != 0; i++, k >>= 1)
        if (k & 1)
            p *= _fpos[i];
    return p;
}
