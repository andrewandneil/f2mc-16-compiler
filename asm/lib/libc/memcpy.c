/* memcpy (C90 7.11.2.1). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME memcpy
#endif

void P1 *NAME(void P1 *s1, const void P2 *s2, size_t n)
{
    unsigned char P1 *d = s1;
    const unsigned char P2 *s = s2;

    for (; n != 0; n--)
        *d++ = *s++;
    return s1;
}
