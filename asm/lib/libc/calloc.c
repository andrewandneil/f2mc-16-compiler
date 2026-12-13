/* calloc (C90 7.10.3.1). SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include <string.h>

void *calloc(size_t nmemb, size_t size)
{
    void *p;

    if (size != 0 && nmemb > 0xFFFFu / size)
        return NULL;
    p = malloc(nmemb * size);
    if (p != NULL)
        memset(p, 0, nmemb * size);
    return p;
}
