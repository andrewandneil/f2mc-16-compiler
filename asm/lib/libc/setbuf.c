/* setbuf (C90 7.9.5.5). SPDX-License-Identifier: MIT */
#include "_stdio.h"

void setbuf(FILE *stream, char *buf)
{
    setvbuf(stream, buf, buf != NULL ? _IOFBF : _IONBF, BUFSIZ);
}
