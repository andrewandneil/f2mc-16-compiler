/* strlen (C90 7.11.6.3). SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strlen
#endif

size_t NAME(const char P1 *s)
{
    const char P1 *p = s;

    while (*p != '\0')
        p++;
    return (size_t)(p - s);
}
