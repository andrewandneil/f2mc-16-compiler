/* scanf (C90 7.9.6.4). SPDX-License-Identifier: MIT */
#include <stdarg.h>
#include "_stdio.h"

extern int _doscan(FILE *, const char *, const char *, va_list);

int scanf(const char *format, ...)
{
    va_list ap;
    int n;

    va_start(ap, format);
    n = _doscan(stdin, NULL, format, ap);
    va_end(ap);
    return n;
}
