/* errno.h: errors (C90 7.1.4).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * The values follow the ones programs built with fcc907s expect; see
 * asm/LIB-NOTES.md. */

#ifndef __ERRNO_H__
#define __ERRNO_H__

extern int errno;

#define EDOM    29      /* argument outside a function's domain */
#define ERANGE  33      /* result out of range */

#endif /* __ERRNO_H__ */
