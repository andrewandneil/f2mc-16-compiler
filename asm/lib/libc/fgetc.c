/* fgetc (C90 7.9.7.1). An empty buffer is filled with one read of the
 * whole buffer; an unbuffered stream reads one character at a time.
 * SPDX-License-Identifier: MIT */
#include "_stdio.h"

int fgetc(FILE *stream)
{
    char ch;
    int n;

    if (stream->bptr == NULL || (stream->inf & _FMODE) == 0) {
        if (stream->rs != 0) {
            n = stream->rs & 0xFF;
            stream->rs = 0;
            return n;
        }
        n = read(stream->no, &ch, 1);
        if (n == 1)
            return (unsigned char)ch;
    } else {
        if (stream->rs > 0) {
            stream->rs--;
            return (unsigned char)*stream->cptr++;
        }
        n = read(stream->no, stream->bptr, stream->bsize);
        if (n > 0) {
            stream->cptr = stream->bptr;
            stream->rs = n - 1;
            return (unsigned char)*stream->cptr++;
        }
    }
    stream->inf |= n < 0 ? _FERR : _FEOF;
    return EOF;
}
