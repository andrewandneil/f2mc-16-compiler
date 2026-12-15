/* strchr (C90 7.11.5.2): the terminating null counts as part of the
 * string. SPDX-License-Identifier: MIT */
#include <stddef.h>
#include "_variant.h"
#ifndef NAME
#define NAME strchr
#endif

char P1 *NAME(const char P1 *s, int c)
{
    char ch = (char)c;

    for (;; s++) {
        if (*s == ch)
            return (char P1 *)s;
        if (*s == '\0')
            return NULL;
    }
}
