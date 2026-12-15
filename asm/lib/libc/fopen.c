/* fopen (C90 7.9.5.3). The file is opened with mode 0777 (FccE 8.5.1).
 * SPDX-License-Identifier: MIT */
#include "_stdio.h"

FILE *fopen(const char *filename, const char *mode)
{
    FILE *f;
    int flags, fd, i;

    flags = _fmode(mode);
    if (flags == -1)
        return NULL;
    for (i = 0; ; i++) {
        if (i == _NSTREAM)
            return NULL;
        f = &_ptr_file->StreamArea[i];
        if (f->no == -1)
            break;
    }
    fd = open((char *)filename, flags, 0777);
    if (fd < 0)
        return NULL;
    f->inf = 0;
    f->pad = 0;
    _fsetup(f, fd);
    return f;
}
