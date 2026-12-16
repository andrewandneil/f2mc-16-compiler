/* puts (C90 7.9.7.10): returns the number of characters written,
 * new-line included. SPDX-License-Identifier: MIT */
#include "_stdio.h"

int puts(const char *s)
{
    int n = fputs(s, stdout);

    if (n == EOF || fputc('\n', stdout) == EOF)
        return EOF;
    return n + 1;
}
