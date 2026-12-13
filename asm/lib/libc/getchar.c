/* getchar (C90 7.9.7): the function behind the macro. SPDX-License-Identifier: MIT */
#include <stdio.h>

int (getchar)(void) { return fgetc(stdin); }
