/* strcat (C90 7.11.3.1). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strcat
#endif

char P1 *NAME(char P1 *s1, const char P2 *s2)
{
    char P1 *d = s1;

    while (*d != '\0')
        d++;
    while ((*d++ = *s2++) != '\0')
        ;
    return s1;
}
