/* atexit (C90 7.10.4.2): up to 32 functions, as the standard requires;
 * a full table is refused with a non-zero result. SPDX-License-Identifier: MIT */
#include <stdlib.h>

#define NATEXIT 32

void (*_atexitf[NATEXIT])(void);
int _natexit;

int atexit(void (*func)(void))
{
    if (_natexit >= NATEXIT)
        return 1;
    _atexitf[_natexit++] = func;
    return 0;
}
