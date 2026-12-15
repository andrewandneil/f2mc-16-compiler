/* iostate: which I/O ports are in use. Files 0, 1 and 2 (standard input,
 * output and error) start open. SPDX-License-Identifier: MIT */
#include "_io.h"

char _ioopen[_IO_NFILES] = { 1, 1, 1, 0, 0 };
