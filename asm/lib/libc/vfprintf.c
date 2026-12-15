/* vfprintf (C90 7.9.6.7). SPDX-License-Identifier: MIT */
#include <stdarg.h>
#include "_stdio.h"

extern int _doprnt(FILE *, char **, const char *, va_list);

int vfprintf(FILE *stream, const char *format, va_list arg)
{
    return _doprnt(stream, NULL, format, arg);
}
