/* The stream area: _ptr_file names it before _stream_init runs, so that
 * a program that never calls _stream_init still finds a stream table.
 * SPDX-License-Identifier: MIT */
#include "_stdio.h"

FILE _streams[_NSTREAM];
static _PTRFILE ptrfile = { 0, _NSTREAM, _streams };
_PTRFILE *_ptr_file = &ptrfile;
