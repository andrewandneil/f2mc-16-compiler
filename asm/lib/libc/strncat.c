/* strncat (C90 7.11.3.2): appends at most n characters, then a null.
 * SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strncat
#endif

char P1 *NAME(char P1 *s1, const char P2 *s2, size_t n)
{
    char P1 *d = s1;

    while (*d != '\0')
        d++;
    for (; n != 0 && *s2 != '\0'; n--)
        *d++ = *s2++;
    *d = '\0';
    return s1;
}
