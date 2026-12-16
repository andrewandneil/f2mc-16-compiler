/* fgets (C90 7.9.7.2): reads at most n - 1 characters. With n of 1 or
 * less nothing is read and NULL returned. SPDX-License-Identifier: MIT */
#include "_stdio.h"

char *fgets(char *s, int n, FILE *stream)
{
    char *p = s;
    int c;

    if (n <= 1)
        return NULL;
    while (--n > 0) {
        c = fgetc(stream);
        if (c == EOF) {
            if (p == s || (stream->inf & _FERR))
                return NULL;
            break;
        }
        *p++ = (char)c;
        if (c == '\n')
            break;
    }
    *p = '\0';
    return s;
}
