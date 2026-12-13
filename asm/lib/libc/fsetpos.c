/* fsetpos (C90 7.9.9.3). SPDX-License-Identifier: MIT */
#include "_stdio.h"

int fsetpos(FILE *stream, const fpos_t *pos)
{
    return fseek(stream, *pos, SEEK_SET);
}
