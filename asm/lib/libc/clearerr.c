/* clearerr (C90 7.9.10.1). SPDX-License-Identifier: MIT */
#include "_stdio.h"

void clearerr(FILE *stream)
{
    stream->inf &= ~(_FERR | _FEOF);
}
