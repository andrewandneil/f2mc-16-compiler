/* div (C90 7.10.6.2): the quotient rounds towards zero. SPDX-License-Identifier: MIT */
#include <stdlib.h>

div_t div(int numer, int denom)
{
    div_t r;

    r.quot = numer / denom;
    r.rem = numer % denom;
    return r;
}
