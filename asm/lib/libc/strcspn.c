/* strcspn (C90 7.11.5.3). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strcspn
#endif

size_t NAME(const char P1 *s1, const char P2 *s2)
{
    size_t n;
    const char P2 *p;

    for (n = 0; s1[n] != '\0'; n++)
        for (p = s2; *p != '\0'; p++)
            if (*p == s1[n])
                return n;
    return n;
}
