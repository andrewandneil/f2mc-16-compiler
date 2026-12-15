/* memchr (C90 7.11.5.1). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME memchr
#endif

void P1 *NAME(const void P1 *s, int c, size_t n)
{
    const unsigned char P1 *p = s;
    unsigned char ch = (unsigned char)c;

    for (; n != 0; n--, p++)
        if (*p == ch)
            return (void P1 *)p;
    return NULL;
}
