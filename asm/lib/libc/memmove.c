/* memmove (C90 7.11.2.2): copies through overlap, backwards when the
 * destination is above the source. SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME memmove
#endif

void P1 *NAME(void P1 *s1, const void P2 *s2, size_t n)
{
    unsigned char P1 *d = s1;
    const unsigned char P2 *s = s2;

    if ((unsigned long)(void __far *)d > (unsigned long)(const void __far *)s) {
        d += n;
        s += n;
        for (; n != 0; n--) {
            d--;
            s--;
            *d = *s;
        }
    } else {
        for (; n != 0; n--)
            *d++ = *s++;
    }
    return s1;
}
