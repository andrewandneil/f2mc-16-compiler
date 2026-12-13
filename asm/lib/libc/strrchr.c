/* strrchr (C90 7.11.5.5): the terminating null counts as part of the
 * string. SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strrchr
#endif

char P1 *NAME(const char P1 *s, int c)
{
    const char P1 *last = NULL;
    char ch = (char)c;

    for (;; s++) {
        if (*s == ch)
            last = s;
        if (*s == '\0')
            return (char P1 *)last;
    }
}
