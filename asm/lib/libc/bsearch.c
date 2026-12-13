/* bsearch (C90 7.10.5.1). SPDX-License-Identifier: MIT
 *
 * Binary search; each step compares the key with the element in the
 * middle of the range, rounding down, and returns the first element
 * found equal (the original library's order of comparisons). */
#include <stdlib.h>

void *bsearch(const void *key, const void *base, size_t nmemb, size_t size,
              int (*compar)(const void *, const void *))
{
    size_t lo = 0, hi = nmemb, mid;
    const char *p;
    int c;

    while (lo < hi) {
        mid = lo + (hi - lo - 1) / 2;
        p = (const char *)base + mid * size;
        c = compar(key, p);
        if (c == 0)
            return (void *)p;
        if (c < 0)
            hi = mid;
        else
            lo = mid + 1;
    }
    return NULL;
}
