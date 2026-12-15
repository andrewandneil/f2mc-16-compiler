/* fscanf (C90 7.9.6.2). SPDX-License-Identifier: MIT */
#include <stdarg.h>
#include "_stdio.h"

extern int _doscan(FILE *, const char *, const char *, va_list);

int fscanf(FILE *stream, const char *format, ...)
{
    va_list ap;
    int n;

    va_start(ap, format);
    n = _doscan(stream, NULL, format, ap);
    va_end(ap);
    return n;
}
