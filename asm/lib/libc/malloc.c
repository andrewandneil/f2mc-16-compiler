/* malloc (C90 7.10.3.3): malloc(0) gives NULL. SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include "_heap.h"

void *malloc(size_t size)
{
    if (size == 0 || size > 0xFFFCu)
        return NULL;
    return _halloc((size + (_HUNIT - 1)) & ~(_HUNIT - 1u));
}
