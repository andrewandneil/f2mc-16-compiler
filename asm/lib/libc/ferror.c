/* ferror (C90 7.9.10.3). SPDX-License-Identifier: MIT */
#include "_stdio.h"

int ferror(FILE *stream)
{
    return stream->inf & _FERR;
}
