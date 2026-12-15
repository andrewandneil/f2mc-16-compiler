/* strstr (C90 7.11.5.7): an empty s2 is found at the start of s1.
 * SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strstr
#endif

char P1 *NAME(const char P1 *s1, const char P2 *s2)
{
    const char P1 *a;
    const char P2 *b;

    for (;; s1++) {
        for (a = s1, b = s2; *b != '\0' && *a == *b; a++, b++)
            ;
        if (*b == '\0')
            return (char P1 *)s1;
        if (*s1 == '\0')
            return NULL;
    }
}
