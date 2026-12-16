/* limits.h: sizes of integer types (C90 5.2.4.2.1).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * int is 16 bits, long 32. CHAR_MIN and CHAR_MAX are those of signed char,
 * as fcc907s programs expect (asm/LIB-NOTES.md). */

#ifndef __LIMITS_H__
#define __LIMITS_H__

#define MB_LEN_MAX   1
#define CHAR_BIT     8
#define SCHAR_MIN    (-SCHAR_MAX-1)
#define SCHAR_MAX    127
#define UCHAR_MAX    255U
#define CHAR_MIN     SCHAR_MIN
#define CHAR_MAX     SCHAR_MAX
#define INT_MIN      (-INT_MAX-1)
#define INT_MAX      32767
#define UINT_MAX     65535U
#define SHRT_MIN     (-SHRT_MAX-1)
#define SHRT_MAX     32767
#define USHRT_MAX    65535U
#define LONG_MIN     (-LONG_MAX-1)
#define LONG_MAX     2147483647L
#define ULONG_MAX    4294967295UL

#endif /* __LIMITS_H__ */
