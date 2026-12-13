/* labs (C90 7.10.6.3). SPDX-License-Identifier: MIT */
#include <stdlib.h>

long int labs(long int j)
{
    return j < 0 ? -j : j;
}
