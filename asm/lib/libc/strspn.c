/* strspn (C90 7.11.5.6). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strspn
#endif

size_t NAME(const char P1 *s1, const char P2 *s2)
{
    size_t n;
    const char P2 *p;

    for (n = 0; s1[n] != '\0'; n++) {
        for (p = s2; *p != s1[n]; p++)
            if (*p == '\0')
                return n;
    }
    return n;
}
