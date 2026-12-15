/* memcmp (C90 7.11.4.1): the difference of the first pair of bytes that
 * differ, as unsigned char. SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME memcmp
#endif

int NAME(const void P1 *s1, const void P2 *s2, size_t n)
{
    const unsigned char P1 *a = s1;
    const unsigned char P2 *b = s2;

    for (; n != 0; n--, a++, b++)
        if (*a != *b)
            return *a - *b;
    return 0;
}
