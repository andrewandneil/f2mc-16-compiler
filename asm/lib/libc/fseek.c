/* fseek (C90 7.9.9.2): output in the buffer is written first; for
 * SEEK_CUR the characters read ahead are allowed for. The buffer is
 * emptied even if lseek fails. SPDX-License-Identifier: MIT */
#include "_stdio.h"

int fseek(FILE *stream, long offset, int whence)
{
    long r;

    if (whence != SEEK_SET && whence != SEEK_CUR && whence != SEEK_END)
        return -1;
    if (stream->inf & _FDIRTY)
        _fwflush(stream);
    if (whence == SEEK_CUR && stream->rs > 0)
        offset -= stream->rs;
    r = lseek(stream->no, offset, whence);
    stream->cptr = stream->bptr;
    stream->rs = 0;
    stream->inf &= ~_FEOF;
    return r == -1L ? -1 : 0;
}
