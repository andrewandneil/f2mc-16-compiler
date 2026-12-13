/* strncpy (C90 7.11.2.4): pads with nulls up to n characters.
 * SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strncpy
#endif

char P1 *NAME(char P1 *s1, const char P2 *s2, size_t n)
{
    char P1 *d = s1;

    for (; n != 0 && *s2 != '\0'; n--)
        *d++ = *s2++;
    for (; n != 0; n--)
        *d++ = '\0';
    return s1;
}
