/* fputc (C90 7.9.7.3). A buffered stream is written out when its buffer
 * becomes full, and a line buffered one also after a new-line; an
 * unbuffered stream writes each character. SPDX-License-Identifier: MIT */
#include "_stdio.h"

int fputc(int c, FILE *stream)
{
    char ch = (char)c;
    int w;

    if (stream->bptr == NULL || (stream->inf & _FMODE) == 0) {
        w = write(stream->no, &ch, 1);
        if (w == 1)
            return (unsigned char)ch;
        if (w < 0)
            stream->inf |= _FERR;
        return EOF;
    }
    *stream->cptr = ch;
    stream->cptr = stream->cptr + 1;    /* fcc907 miscompiles *p->m++ with far data (LIB-NOTES.md) */
    stream->inf |= _FDIRTY;
    /* (int): fcc907 compares a far pointer difference with an int as
       longs without widening the int (LIB-NOTES.md) */
    if ((int)(stream->cptr - stream->bptr) >= stream->bsize
        || ((stream->inf & _FLBF) && ch == '\n')) {
        if (_fwflush(stream) != 0)
            return EOF;
    }
    return (unsigned char)ch;
}
