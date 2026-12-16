/* _float.h: what the floating-point functions of the library share.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * A double is IEEE 754 double precision, stored low word first: w[3] holds
 * the sign, the 11-bit exponent and the top 4 bits of the fraction. */

union _dbl {
    double d;
    unsigned int w[4];
};

#define _DEXP(u)  ((int)((u).w[3] >> 4) & 0x7FF)     /* biased exponent */
#define _DSIGN(u) ((u).w[3] & 0x8000)

extern const double _fpos[9], _fneg[9];   /* 10^(2^i), 10^-(2^i) */
extern double _fpow10(int k);
