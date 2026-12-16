/* printf (C90 7.9.6.3). SPDX-License-Identifier: MIT */
#include <stdarg.h>
#include "_stdio.h"

extern int _doprnt(FILE *, char **, const char *, va_list);

int printf(const char *format, ...)
{
    va_list ap;
    int n;

    va_start(ap, format);
    n = _doprnt(stdout, NULL, format, ap);
    va_end(ap);
    return n;
}
