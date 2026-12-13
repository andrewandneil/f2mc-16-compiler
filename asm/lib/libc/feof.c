/* feof (C90 7.9.10.2). SPDX-License-Identifier: MIT */
#include "_stdio.h"

int feof(FILE *stream)
{
    return stream->inf & _FEOF;
}
