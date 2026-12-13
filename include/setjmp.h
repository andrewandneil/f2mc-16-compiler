/* setjmp.h: non-local jumps (C90 7.6).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * jmp_buf holds the registers and return address _setjmp saves; its size
 * follows fcc907s programs (asm/LIB-NOTES.md). */

#ifndef __SETJMP_H__
#define __SETJMP_H__

typedef int jmp_buf[10];

#define setjmp(env) _setjmp(env)

extern void longjmp(jmp_buf, int);
extern int _setjmp(jmp_buf);

#endif /* __SETJMP_H__ */
