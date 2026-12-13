/* strtoul (C90 7.10.1.6): a minus sign negates the value as unsigned
 * long; out of range gives ULONG_MAX and errno = ERANGE, whatever the
 * sign. SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include <errno.h>
#include <limits.h>
#include "_strto.h"

unsigned long int strtoul(const char *nptr, char **endptr, int base)
{
    int f;
    unsigned long v = _strto(nptr, endptr, base, &f);

    if (f & _STRTO_OVF) {
        errno = ERANGE;
        return ULONG_MAX;
    }
    return (f & _STRTO_NEG) ? 0UL - v : v;
}
