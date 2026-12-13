/* ldiv (C90 7.10.6.4). SPDX-License-Identifier: MIT */
#include <stdlib.h>

ldiv_t ldiv(long int numer, long int denom)
{
    ldiv_t r;

    r.quot = numer / denom;
    r.rem = numer % denom;
    return r;
}
