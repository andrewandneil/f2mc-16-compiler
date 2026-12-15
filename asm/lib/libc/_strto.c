/* _strto: the subject sequence of strtol and strtoul (C90 7.10.1.5-6):
 * white space, an optional sign, an optional 0x/0X for base 16 or 0, and
 * digits of the base. Returns the magnitude; *flags says whether there was
 * a minus sign and whether the magnitude overflowed. With no digits,
 * *endptr is nptr. As in the original library, 0x is taken as a prefix
 * even when no hex digit follows, so "0x" converts nothing. SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include <ctype.h>
#include "_strto.h"

static int digit(int c)
{
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'z')
        return c - 'a' + 10;
    if (c >= 'A' && c <= 'Z')
        return c - 'A' + 10;
    return 99;
}

unsigned long _strto(const char *nptr, char **endptr, int base, int *flags)
{
    const char *s = nptr;
    unsigned long v = 0, lim;
    int d, any = 0, f = 0;

    while (isspace((unsigned char)*s))
        s++;
    if (*s == '-') {
        f = _STRTO_NEG;
        s++;
    } else if (*s == '+') {
        s++;
    }
    if (base < 0 || base == 1 || base > 36) {
        s = nptr;
        goto done;
    }
    if ((base == 0 || base == 16) && s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) {
        s += 2;
        base = 16;
    } else if (base == 0) {
        base = s[0] == '0' ? 8 : 10;
    }
    lim = 0xFFFFFFFFUL / (unsigned long)base;
    for (; (d = digit((unsigned char)*s)) < base; s++) {
        any = 1;
        if (v > lim || (v == lim && (unsigned long)d > 0xFFFFFFFFUL % (unsigned long)base))
            f |= _STRTO_OVF;
        v = v * (unsigned long)base + (unsigned long)d;
    }
    if (!any)
        s = nptr;
done:
    if (endptr != NULL)
        *endptr = (char *)s;
    *flags = f;
    return any ? v : 0;
}
