/* fgetpos (C90 7.9.9.1): the position is the ftell value.
 * SPDX-License-Identifier: MIT */
#include "_stdio.h"

int fgetpos(FILE *stream, fpos_t *pos)
{
    long p = ftell(stream);

    if (p == -1L)
        return -1;
    *pos = p;
    return 0;
}
