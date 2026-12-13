/* memset (C90 7.11.6.1). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME memset
#endif

void P1 *NAME(void P1 *s, int c, size_t n)
{
    unsigned char P1 *p = s;

    for (; n != 0; n--)
        *p++ = (unsigned char)c;
    return s;
}
