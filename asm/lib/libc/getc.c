/* getc (C90 7.9.7): the function behind the macro. SPDX-License-Identifier: MIT */
#include <stdio.h>

int (getc)(FILE *stream) { return fgetc(stream); }
