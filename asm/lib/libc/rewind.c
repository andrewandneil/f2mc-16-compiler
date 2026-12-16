/* rewind (C90 7.9.9.5). SPDX-License-Identifier: MIT */
#include "_stdio.h"

void rewind(FILE *stream)
{
    fseek(stream, 0L, SEEK_SET);
    stream->inf &= ~(_FERR | _FEOF);
}
