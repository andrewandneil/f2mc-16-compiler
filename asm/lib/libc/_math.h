/* _math.h: what the functions of math.h share.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * The arithmetic is the floating-point helpers' (rtlfp.asm), which take a
 * zero exponent for zero: a denormal argument or result counts as 0.
 * Where a result needs more than a double's precision it is carried as a
 * pair hi + lo, with Knuth's exact sum and Dekker's exact product. */
#include <math.h>
#include <errno.h>
#include "_float.h"

#define _OVL    709.782712893384        /* exp(x) overflows from here on */
#define _PIO2H  1.5707963267948966      /* pi/2 = _PIO2H + _PIO2L */
#define _PIO2L  6.123233995736766e-17
#define _PIH    3.141592653589793       /* pi = _PIH + _PIL */
#define _PIL    1.2246467991473532e-16

/* the NaN of a domain error, made from x as Softune makes it */
#define _MDOM_OR    0   /* x with 7FF8H ORed into its top word */
#define _MDOM_LOW   1   /* 7FF8H over x's low 48 bits */
#define _MDOM_PLAIN 2   /* 7FF8000000000000H */
#define _MDOM_SIGN  3   /* the same with x's sign */
extern double _mdom(double x, int how);         /* sets EDOM */
extern double _mrange(int neg, int big);        /* sets ERANGE: +-HUGE_VAL or +-0 */
extern double _mneg(double x);                  /* -x, the sign bit flipped */
extern double _mzero(double x);                 /* x; for a zero exponent, 0 with x's sign */
extern double _mint(double x);                  /* x without its fraction (toward 0) */
extern double _mscale(double x, int k);         /* x * 2^k; 0 below DBL_MIN, inf above DBL_MAX */
extern double _m2sum(double a, double b, double *lo);  /* a + b = result + *lo exactly */
extern double _m2mul(double a, double b, double *lo);  /* a * b = result + *lo exactly */
extern double _mexp(double x, double xl, int *flow);   /* e^(x + xl); flow 1 over, -1 under */
extern double _mexpm1(double x);                /* e^x - 1 */
extern double _mlog(double x, double *lo);      /* log x = result + *lo; x positive, normal */
extern int _mrem(double x, double *r, double *rl);     /* x - n pi/2 = *r + *rl; n mod 4 */
extern double _msin(double r, double rl);       /* sin and cos of r + rl, |r| <= pi/4 */
extern double _mcos(double r, double rl);
extern double _matan(double a, double al, double *lo); /* atan(a + al) = result + *lo, 0 <= a <= 1 */
extern double _mdsub(double ah, double al, double bh, double bl, double *lo);  /* (ah + al) - (bh + bl) */
extern double _mdiv(double n, double nl, double d, double dl, double *lo);  /* (n + nl) / (d + dl) */
