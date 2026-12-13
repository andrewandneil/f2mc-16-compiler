/* fflush (C90 7.9.5.2). fflush(NULL) flushes every open stream. For an
 * input stream, characters read ahead into the buffer are given back to
 * the file with lseek. SPDX-License-Identifier: MIT */
#include <string.h>
#include "_stdio.h"

/* Writes out the buffer. If the file takes only part of it the rest moves
   to the front of the buffer; a failed write sets the error indicator. */
int _fwflush(FILE *f)
{
    int n = f->cptr - f->bptr, w;

    w = write(f->no, f->bptr, n);
    if (w == n) {
        f->cptr = f->bptr;
        f->inf &= ~_FDIRTY;
        return 0;
    }
    if (w < 0) {
        f->inf |= _FERR;
    } else {
        char *b = f->bptr;

        memmove(b, b + w, n - w);
        f->cptr = b + (n - w);  /* b: fcc907 miscompiles p->m = p->n + x with far data (LIB-NOTES.md) */
    }
    return EOF;
}

int fflush(FILE *stream)
{
    int i, r;

    if (stream == NULL) {
        r = 0;
        for (i = 0; i < _ptr_file->NumberofStream; i++)
            if (_ptr_file->StreamArea[i].no != -1 && fflush(&_ptr_file->StreamArea[i]) != 0)
                r = EOF;
        return r;
    }
    if (stream->no == -1)
        return EOF;
    if (stream->inf & _FDIRTY)
        return _fwflush(stream);
    if (stream->rs > 0) {
        lseek(stream->no, -(long)stream->rs, SEEK_CUR);
        stream->cptr = stream->bptr;
        stream->rs = 0;
    }
    return 0;
}
