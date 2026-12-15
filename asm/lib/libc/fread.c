/* fread (C90 7.9.8.1): a partly read last element is consumed but not
 * counted. SPDX-License-Identifier: MIT */
#include "_stdio.h"

size_t fread(void *ptr, size_t size, size_t nmemb, FILE *stream)
{
    char *p = ptr;
    size_t i, n = size * nmemb;
    int c;

    if (size == 0 || nmemb == 0)
        return 0;
    for (i = 0; i < n; i++) {
        c = fgetc(stream);
        if (c == EOF)
            break;
        p[i] = (char)c;
    }
    return i / size;
}
