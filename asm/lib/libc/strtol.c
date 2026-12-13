/* strtol (C90 7.10.1.5): out of range gives LONG_MAX or LONG_MIN and
 * errno = ERANGE. SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include <errno.h>
#include <limits.h>
#include "_strto.h"

long int strtol(const char *nptr, char **endptr, int base)
{
    int f;
    unsigned long v = _strto(nptr, endptr, base, &f);

    if (f & _STRTO_NEG) {
        if ((f & _STRTO_OVF) || v > 0x80000000UL) {
            errno = ERANGE;
            return LONG_MIN;
        }
        return (long)(0UL - v);
    }
    if ((f & _STRTO_OVF) || v > 0x7FFFFFFFUL) {
        errno = ERANGE;
        return LONG_MAX;
    }
    return (long)v;
}
