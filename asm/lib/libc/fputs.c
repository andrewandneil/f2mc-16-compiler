/* fputs (C90 7.9.7.4): returns the number of characters written. An
 * unbuffered stream gets the string in one write. SPDX-License-Identifier: MIT */
#include <string.h>
#include "_stdio.h"

int fputs(const char *s, FILE *stream)
{
    int n = (int)strlen(s), i, w;

    if (stream->bptr == NULL || (stream->inf & _FMODE) == 0) {
        if (n == 0)
            return 0;
        w = write(stream->no, (char *)s, n);
        if (w == n)
            return n;
        if (w < 0)
            stream->inf |= _FERR;
        return EOF;
    }
    for (i = 0; i < n; i++)
        if (fputc(s[i], stream) == EOF)
            return EOF;
    return n;
}
