/* _io.h: shared state of the simulator low-level library.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT */
#define _IO_NFILES 5
extern volatile unsigned char _ioport[_IO_NFILES];   /* ioport.asm */
extern char _ioopen[_IO_NFILES];                      /* iostate.c */
