/* fclose (C90 7.9.5.1). If the buffer cannot be written out the file
 * stays open and EOF is returned. SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include "_stdio.h"

int fclose(FILE *stream)
{
    int r;

    if (stream->no == -1)
        return EOF;
    if ((stream->inf & _FDIRTY) && _fwflush(stream) != 0)
        return EOF;
    r = close(stream->no);
    if (stream->inf & _FMYBUF)
        free(stream->bptr);
    stream->no = -1;
    stream->inf = 0;
    stream->pad = 0;
    stream->bptr = NULL;
    stream->bsize = 0;
    stream->cptr = NULL;
    stream->rs = 0;
    return r < 0 ? EOF : 0;
}
