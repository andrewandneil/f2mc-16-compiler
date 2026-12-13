/* abort (C90 7.10.4.1): closes the streams (FccE 8.4) and ends the
 * program with _abort; atexit functions are not called.
 * SPDX-License-Identifier: MIT */
#include <stdlib.h>

extern void _fcloseall(void);
extern void _abort(void);

void abort(void)
{
    _fcloseall();
    _abort();
}
