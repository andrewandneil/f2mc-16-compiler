/* fwrite (C90 7.9.8.2): an unbuffered stream gets one write per element.
 * SPDX-License-Identifier: MIT */
#include "_stdio.h"

size_t fwrite(const void *ptr, size_t size, size_t nmemb, FILE *stream)
{
    const char *p = ptr;
    size_t i, n;
    int w;

    if (size == 0 || nmemb == 0)
        return 0;
    if (stream->bptr == NULL || (stream->inf & _FMODE) == 0) {
        for (i = 0; i < nmemb; i++, p += size) {
            w = write(stream->no, (char *)p, (int)size);
            if (w != (int)size) {
                if (w < 0)
                    stream->inf |= _FERR;
                break;
            }
        }
        return i;
    }
    n = size * nmemb;
    for (i = 0; i < n; i++)
        if (fputc(p[i], stream) == EOF)
            break;
    return i / size;
}
