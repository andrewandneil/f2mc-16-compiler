/* atoi (C90 7.10.1.2): decimal digits after white space and a sign; the
 * value wraps in int on overflow and errno is not set, as in the original
 * library (asm/LIB-NOTES.md). SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include <ctype.h>

int atoi(const char *nptr)
{
    int v = 0, neg = 0;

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
