/* atol (C90 7.10.1.3): as atoi, in long. SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include <ctype.h>

long int atol(const char *nptr)
{
    long v = 0;
    int neg = 0;

    while (isspace((unsigned char)*nptr))
        nptr++;
    if (*nptr == '-') {
        neg = 1;
        nptr++;
    } else if (*nptr == '+') {
        nptr++;
    }
    while (*nptr >= '0' && *nptr <= '9')
        v = v * 10 + (*nptr++ - '0');
    return neg ? -v : v;
}
