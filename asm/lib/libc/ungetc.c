/* ungetc (C90 7.9.7.11): one character can always be pushed back after
 * one has been read; it goes back into the buffer. An unbuffered stream
 * holds one pushed-back character. SPDX-License-Identifier: MIT */
#include "_stdio.h"

int ungetc(int c, FILE *stream)
{
    if (c == EOF)
        return EOF;
    if (stream->bptr == NULL || (stream->inf & _FMODE) == 0) {
        if (stream->rs != 0)
            return EOF;
        stream->rs = (int)(_FPUSHED | (unsigned char)c);
    } else {
        if (stream->cptr == stream->bptr)
            return EOF;
        stream->cptr = stream->cptr - 1;    /* fcc907 miscompiles *p->m++ with far data (LIB-NOTES.md) */
        *stream->cptr = (char)c;
        stream->rs++;
    }
    stream->inf &= ~_FEOF;
    return (unsigned char)c;
}
