/* sscanf (C90 7.9.6.6). SPDX-License-Identifier: MIT */
#include <stdarg.h>
#include "_stdio.h"

extern int _doscan(FILE *, const char *, const char *, va_list);

int sscanf(const char *s, const char *format, ...)
{
    va_list ap;
    int n;

    va_start(ap, format);
    n = _doscan(NULL, s, format, ap);
    va_end(ap);
    return n;
}
