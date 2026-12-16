/* abs (C90 7.10.6.1): abs(INT_MIN) is INT_MIN. SPDX-License-Identifier: MIT */
#include <stdlib.h>

int abs(int j)
{
    return j < 0 ? -j : j;
}
