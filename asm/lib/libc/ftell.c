/* ftell (C90 7.9.9.4). SPDX-License-Identifier: MIT */
#include "_stdio.h"

long ftell(FILE *stream)
{
    long p = lseek(stream->no, 0L, SEEK_CUR);

    if (p == -1L)
        return -1L;
    if (stream->inf & _FDIRTY)
        return p + (stream->cptr - stream->bptr);
    if (stream->rs > 0)
        return p - stream->rs;
    return p;
}
