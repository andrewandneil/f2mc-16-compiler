/* qsort (C90 7.10.5.2). SPDX-License-Identifier: MIT
 *
 * Quicksort. The middle element is the pivot and is moved to the front;
 * the range is partitioned from both ends; the lower part is sorted
 * first. A part of two elements is put in order with one comparison.
 * The comparisons made, and so the order left among equal elements,
 * are those of the original library (asm/LIB-NOTES.md). */
#include <stdlib.h>

static void swap(char *a, char *b, size_t size)
{
    char t;

    while (size-- != 0) {
        t = *a;
        *a++ = *b;
        *b++ = t;
    }
}

static void sort(char *lo, char *hi, size_t size,
                 int (*cmp)(const void *, const void *), int top)
{
    char *i, *j;

    if (lo >= hi)
        return;
    if (!top && hi - lo == (int)size) {
        if (cmp(lo, hi) > 0)
            swap(lo, hi, size);
        return;
    }
    swap(lo, lo + (size_t)((hi - lo) / (int)size / 2) * size, size);
    i = lo + size;
    j = hi;
    for (;;) {
        while (cmp(lo, j) < 0)
            j -= size;
        while (i < j && cmp(i, lo) <= 0)
            i += size;
        if (i >= j)
            break;
        swap(i, j, size);
        i += size;
        j -= size;
    }
    swap(lo, j, size);
    sort(lo, j - size, size, cmp, 0);
    sort(j + size, hi, size, cmp, 0);
}

void qsort(void *base, size_t nmemb, size_t size,
           int (*compar)(const void *, const void *))
{
    if (nmemb > 1)
        sort((char *)base, (char *)base + (nmemb - 1) * size, size, compar, 1);
}
