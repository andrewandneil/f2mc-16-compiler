/* free (C90 7.10.3.2). SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include "_heap.h"

void free(void *ptr)
{
    if (ptr != NULL)
        _hrelease((struct _hblock *)((char *)ptr - _HHDR));
}
