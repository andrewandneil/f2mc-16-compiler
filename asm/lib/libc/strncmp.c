/* strncmp (C90 7.11.4.4). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strncmp
#endif

int NAME(const char P1 *s1, const char P2 *s2, size_t n)
{
    const unsigned char P1 *a = (const unsigned char P1 *)s1;
    const unsigned char P2 *b = (const unsigned char P2 *)s2;

    for (; n != 0; n--, a++, b++) {
        if (*a != *b)
            return *a - *b;
        if (*a == '\0')
            break;
    }
    return 0;
}
