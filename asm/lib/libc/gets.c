/* gets (C90 7.9.7.7). SPDX-License-Identifier: MIT */
#include "_stdio.h"

char *gets(char *s)
{
    char *p = s;
    int c;

    for (;;) {
        c = fgetc(stdin);
        if (c == EOF) {
            if (p == s || (stdin->inf & _FERR))
                return NULL;
            break;
        }
        if (c == '\n')
            break;
        *p++ = (char)c;
    }
    *p = '\0';
    return s;
}
