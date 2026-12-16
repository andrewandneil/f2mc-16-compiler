/* vsprintf (C90 7.9.6.9). SPDX-License-Identifier: MIT */
#include <stdarg.h>
#include "_stdio.h"

extern int _doprnt(FILE *, char **, const char *, va_list);

int vsprintf(char *s, const char *format, va_list arg)
{
    int n = _doprnt(NULL, &s, format, arg);

    *s = '\0';
    return n;
}
