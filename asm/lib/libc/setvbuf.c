/* setvbuf (C90 7.9.5.6). Anything in the old buffer is dropped. With no
 * buffer given, one of size bytes is allocated; a size of 0 is refused.
 * SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include "_stdio.h"

int setvbuf(FILE *stream, char *buf, int mode, size_t size)
{
    char *b = buf;
    int mine = 0;

    if (mode != _IONBF && mode != _IOLBF && mode != _IOFBF)
        return 1;
    if (mode != _IONBF && buf == NULL && size == 0)
        return 1;
    if (stream->inf & _FMYBUF)
        free(stream->bptr);
    stream->inf &= ~(_FMODE | _FDIRTY | _FMYBUF);
    if (mode == _IONBF) {
        b = NULL;
        size = 0;
    } else if (b == NULL) {
        b = malloc(size);
        if (b == NULL) {
            size = 0;
            mode = _IONBF;
        } else {
            mine = _FMYBUF;
        }
    }
    stream->inf |= (char)(mode | mine);
    stream->bptr = b;
    stream->bsize = (int)size;
    stream->cptr = b;
    stream->rs = 0;
    return 0;
}
