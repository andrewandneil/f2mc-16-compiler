/* assert.h: diagnostics (C90 7.2).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * The interface (names, prototypes, include structure, declaration order)
 * follows the one programs built with fcc907s expect; see asm/LIB-NOTES.md. */

#ifndef __ASSERT_H__
#define __ASSERT_H__

/* Reports a failed assertion: the value, its text, file and line. */
extern void _assert(int, char *, char *, int);

#if defined(NDEBUG)
#define assert(ignore) ((void)0)
#else
#define assert(exp) _assert(exp, #exp, __FILE__, __LINE__)
#endif

#endif /* __ASSERT_H__ */
