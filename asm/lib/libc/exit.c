/* exit (C90 7.10.4.3): calls the atexit functions, last registered
 * first, closes the streams and ends the program with _exit, passing 0
 * for a status of 0 and -1 (EXIT_FAILURE) for any other.
 * SPDX-License-Identifier: MIT */
#include <stdlib.h>

extern void (*_atexitf[])(void);
extern int _natexit;
extern void _fcloseall(void);
extern void _exit(int);

void exit(int status)
{
    while (_natexit > 0)
        _atexitf[--_natexit]();
    _fcloseall();
    _exit(status == 0 ? EXIT_SUCCESS : EXIT_FAILURE);
}
