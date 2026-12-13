/* realloc (C90 7.10.3.4): realloc(NULL, n) is malloc(n); realloc(p, 0)
 * frees p and gives NULL. Otherwise a new block is taken, the data copied
 * and the old block freed. SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include <string.h>
#include "_heap.h"

void *realloc(void *ptr, size_t size)
{
    void *q;
    unsigned int old;

    if (ptr == NULL)
        return malloc(size);
    if (size == 0) {
        free(ptr);
        return NULL;
    }
    q = malloc(size);
    if (q == NULL)
        return NULL;
    old = ((struct _hblock *)((char *)ptr - _HHDR))->size;
    memcpy(q, ptr, old < size ? old : size);
    free(ptr);
    return q;
}
