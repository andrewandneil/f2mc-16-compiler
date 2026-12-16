/* unistd.h: low-level I/O.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * The program supplies these for its hardware; the library's stdio calls
 * them (asm/LIB-NOTES.md, "Low-level I/O"). */

#ifndef __UNISTD_H__
#define __UNISTD_H__

#include <sys/types.h>

extern int write(int, char*, int);
extern int read(int, char*, int);
extern int lseek(int, off_t, int);
extern int close(int);
extern int isatty(int);

#if !defined(SEEK_SET)
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#endif

#endif /* __UNISTD_H__ */
