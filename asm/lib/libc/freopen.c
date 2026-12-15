/* freopen (C90 7.9.5.4): the old file is closed, its buffer kept if the
 * library allocated it; if the new file cannot be opened the stream is
 * left closed. SPDX-License-Identifier: MIT */
#include "_stdio.h"

FILE *freopen(const char *filename, const char *mode, FILE *stream)
{
    int flags, fd;

    flags = _fmode(mode);
    if (flags == -1)
        return NULL;
    if (stream->no != -1) {
        if (stream->inf & _FDIRTY)
            _fwflush(stream);
        close(stream->no);
    }
    fd = open((char *)filename, flags, 0777);
    if (fd < 0) {
        stream->no = -1;
        return NULL;
    }
    _fsetup(stream, fd);
    return stream;
}
