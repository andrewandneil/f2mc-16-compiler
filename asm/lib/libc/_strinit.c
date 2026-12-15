/* _stream_init (FccE 8.2): streams 0, 1 and 2 are stdin, stdout and
 * stderr on file numbers 0, 1 and 2, line buffered with a BUFSIZ buffer
 * each; the rest are free. SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include "_stdio.h"

void _stream_init(void)
{
    FILE *f;
    int i;

    for (i = 0; i < _NSTREAM; i++) {
        f = &_streams[i];
        f->pad = 0;
        f->rs = 0;
        if (i < 3) {
            f->no = i;
            f->bptr = malloc(BUFSIZ);
            f->bsize = f->bptr != NULL ? BUFSIZ : 0;
            f->inf = f->bptr != NULL ? _FLBF : 0;
        } else {
            f->no = -1;
            f->bptr = NULL;
            f->bsize = 0;
            f->inf = 0;
        }
        f->cptr = f->bptr;
    }
}
