/* sprintf (C90 7.9.6.5). SPDX-License-Identifier: MIT */
#include <stdarg.h>
#include "_stdio.h"

extern int _doprnt(FILE *, char **, const char *, va_list);

int sprintf(char *s, const char *format, ...)
{
    va_list ap;
    int n;

    va_start(ap, format);
    n = _doprnt(NULL, &s, format, ap);
    *s = '\0';
    va_end(ap);
    return n;
}
