/* strcmp (C90 7.11.4.2): the difference of the first pair of characters
 * that differ, as unsigned char. SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strcmp
#endif

int NAME(const char P1 *s1, const char P2 *s2)
{
    const unsigned char P1 *a = (const unsigned char P1 *)s1;
    const unsigned char P2 *b = (const unsigned char P2 *)s2;

    while (*a == *b) {
        if (*a == '\0')
            return 0;
        a++;
        b++;
    }
    return *a - *b;
}
