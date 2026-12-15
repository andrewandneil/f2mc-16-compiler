/* _fsetup: makes f a stream on file number fd, as fopen and freopen
 * leave it: line buffered if fd is a terminal, else fully buffered, with
 * a BUFSIZ buffer from malloc (kept if f already has one of those).
 * SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include "_stdio.h"

int _fsetup(FILE *f, int fd)
{
    int mode = isatty(fd) ? _FLBF : _FFBF;

    f->no = fd;
    if (!(f->inf & _FMYBUF) || f->bptr == NULL) {
        f->bptr = malloc(BUFSIZ);
        f->bsize = BUFSIZ;
    }
    if (f->bptr == NULL) {
        f->bsize = 0;
        f->inf = 0;
    } else {
        f->inf = (char)(mode | _FMYBUF);
    }
    f->cptr = f->bptr;
    f->rs = 0;
    return 0;
}
