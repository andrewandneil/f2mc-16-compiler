/* fcntl.h: opening files through the low-level I/O interface.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * open() is supplied by the program for its hardware (asm/LIB-NOTES.md,
 * "Low-level I/O"); the flag values follow fcc907s programs. */

#ifndef __FCNTL_H__
#define __FCNTL_H__

extern int open(char *, int, int);

#define O_RDONLY  0x001
#define O_WRONLY  0x002
#define O_RDWR    0x004
#define O_APPEND  0x008
#define O_CREAT   0x010
#define O_TRUNC   0x100
#define O_BINARY  0x8000

#endif /* __FCNTL_H__ */
