/* strtod (C90 7.10.1.4): a decimal floating constant after white space.
 * SPDX-License-Identifier: MIT
 *
 * As the original library (asm/LIB-NOTES.md, "Floating point"): the first
 * 19 significant digits are taken as an integer, the rest only count
 * towards the exponent; that integer is converted to double (rounded once)
 * and then multiplied by 10^(2^i) or 10^-(2^i) for each bit i of the
 * decimal exponent, from the low bit up. An infinite result is HUGE_VAL
 * and a zero one from non-zero digits 0, each with ERANGE (a denormal
 * result is kept without it). Beyond an exponent of +-511 the original
 * reads past its table; here the result is then HUGE_VAL or 0.
 * There is no hexadecimal form, no infinity and no NaN (C90). */
#include <stdlib.h>
#include <ctype.h>
#include <errno.h>
#include <math.h>
#include "_float.h"

#define MAXDIG  19
#define MAXEXP  512     /* 10^512 is beyond any double */

double strtod(const char *nptr, char **endptr)
{
    const char *s = nptr, *t;
    unsigned int w[4];          /* the digits as an integer, low word first */
    unsigned long c;
    long e = 0, x;
    int neg = 0, nd = 0, any = 0, k, i, xneg;
    double v;
    union _dbl u;

    while (isspace((unsigned char)*s))
        s++;
    if (*s == '-') {
        neg = 1;
        s++;
    } else if (*s == '+')
        s++;
    w[0] = w[1] = w[2] = w[3] = 0;
    for (k = 0; k < 2; k++) {
        /* k 0: the whole part, k 1: the fraction */
        for (; *s >= '0' && *s <= '9'; s++) {
            any = 1;
            if (nd == 0 && *s == '0') {
                if (k)
                    e--;
                continue;
            }
            if (nd < MAXDIG) {
                c = *s - '0';
                for (i = 0; i < 4; i++) {
                    c += (unsigned long)w[i] * 10;
                    w[i] = (unsigned int)c;
                    c >>= 16;
                }
                nd++;
                if (k)
                    e--;
            } else if (!k)
                e++;
        }
        if (k || *s != '.')
            break;
        s++;
    }
    if (!any) {
        if (endptr != NULL)
            *endptr = (char *)nptr;
        return 0.0;
    }
    if (*s == 'e' || *s == 'E') {
        t = s + 1;
        xneg = 0;
        if (*t == '-') {
            xneg = 1;
            t++;
        } else if (*t == '+')
            t++;
        if (*t >= '0' && *t <= '9') {
            x = 0;
            for (; *t >= '0' && *t <= '9'; t++)
                if (x < 100000L)
                    x = x * 10 + (*t - '0');
            e += xneg ? -x : x;
            s = t;
        }
    }
    if (endptr != NULL)
        *endptr = (char *)s;
    v = (double)((unsigned long)w[3] << 16 | w[2]) * 4294967296.0
        + (double)((unsigned long)w[1] << 16 | w[0]);
    if (nd != 0) {
        if (e >= MAXEXP || e <= -MAXEXP)
            v = e > 0 ? HUGE_VAL : 0.0;
        else
            for (k = e < 0 ? (int)-e : (int)e, i = 0; k != 0; k >>= 1, i++)
                if (k & 1)
                    v *= e < 0 ? _fneg[i] : _fpos[i];
        u.d = v;
        if (_DEXP(u) == 0x7FF)
            errno = ERANGE;
        else if (v == 0.0) {
            errno = ERANGE;
            return 0.0;         /* +0 whatever the sign, as the original */
        }
    }
    if (neg)
        v = -v;
    return v;
}
