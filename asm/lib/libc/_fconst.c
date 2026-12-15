/* The limits of float.h that are objects, and HUGE_VAL (math.h): IEEE 754
 * single and double precision, the values the original library has
 * (asm/LIB-NOTES.md, "Floating point"). SPDX-License-Identifier: MIT */
#include <float.h>
#include <math.h>

const float _FFLT_MIN = 1.17549435e-38F;
const float _FFLT_MAX = 3.40282346e+38F;
const float _FFLT_EPS = 1.19209290e-07F;
const double _FDBL_MIN = 2.2250738585072014e-308;
const double _FDBL_MAX = 1.7976931348623157e+308;
const double _FDBL_EPS = 2.2204460492503131e-16;
const double _huge_val = 1e300 * 1e300;         /* infinity */
