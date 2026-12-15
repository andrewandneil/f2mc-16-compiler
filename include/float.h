/* float.h: characteristics of floating types (C90 5.2.4.2.2).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * float is IEEE 754 single precision; double and long double are IEEE 754
 * double precision. The limits that are not integer constants are objects
 * in the library. */

#ifndef __FLOAT_H__
#define __FLOAT_H__

extern const float  _FFLT_MIN, _FFLT_MAX, _FFLT_EPS;
extern const double _FDBL_MIN, _FDBL_MAX, _FDBL_EPS;

#define FLT_RADIX        2
#define FLT_ROUNDS       1          /* round to nearest */

#define FLT_MANT_DIG     24
#define DBL_MANT_DIG     53
#define LDBL_MANT_DIG    DBL_MANT_DIG

#define FLT_DIG          6
#define DBL_DIG          15
#define LDBL_DIG         DBL_DIG

#define FLT_MIN_EXP      -125
#define DBL_MIN_EXP      -1021
#define LDBL_MIN_EXP     DBL_MIN_EXP

#define FLT_MIN_10_EXP   -37
#define DBL_MIN_10_EXP   -307
#define LDBL_MIN_10_EXP  DBL_MIN_10_EXP

#define FLT_MAX_EXP      128
#define DBL_MAX_EXP      1024
#define LDBL_MAX_EXP     DBL_MAX_EXP

#define FLT_MAX_10_EXP   38
#define DBL_MAX_10_EXP   308
#define LDBL_MAX_10_EXP  DBL_MAX_10_EXP

#define FLT_MAX          _FFLT_MAX
#define DBL_MAX          _FDBL_MAX
#define LDBL_MAX         DBL_MAX

#define FLT_EPSILON      _FFLT_EPS
#define DBL_EPSILON      _FDBL_EPS
#define LDBL_EPSILON     DBL_EPSILON

#define FLT_MIN          _FFLT_MIN
#define DBL_MIN          _FDBL_MIN
#define LDBL_MIN         DBL_MIN

#endif /* __FLOAT_H__ */
