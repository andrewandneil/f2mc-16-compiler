/* vprintf (C90 7.9.6.8). SPDX-License-Identifier: MIT */
#include <stdarg.h>
#include "_stdio.h"

extern int _doprnt(FILE *, char **, const char *, va_list);

int vprintf(const char *format, va_list arg)
{
    return _doprnt(stdout, NULL, format, arg);
}
