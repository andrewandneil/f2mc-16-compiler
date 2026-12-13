/* strpbrk (C90 7.11.5.4). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strpbrk
#endif

char P1 *NAME(const char P1 *s1, const char P2 *s2)
{
    const char P2 *p;

    for (; *s1 != '\0'; s1++)
        for (p = s2; *p != '\0'; p++)
            if (*p == *s1)
                return (char P1 *)s1;
    return NULL;
}
