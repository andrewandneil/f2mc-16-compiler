/* sbrk: hands out a fixed area of HEAP_SIZE bytes. Returns the start of
 * the bytes added (the old end), or (char *)-1 when the request does not
 * fit. A negative size gives memory back. SPDX-License-Identifier: MIT */
#ifndef HEAP_SIZE
#define HEAP_SIZE (16 * 1024)
#endif

static char heap[HEAP_SIZE];
static unsigned int used;

char *sbrk(int size)
{
    char *p;

    if (size > 0 ? (unsigned int)size > HEAP_SIZE - used : (unsigned int)-size > used)
        return (char *)-1;
    p = heap + used;
    used += size;
    return p;
}
