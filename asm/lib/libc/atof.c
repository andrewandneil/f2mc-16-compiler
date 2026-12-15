/* atof (C90 7.10.1.1): strtod(nptr, NULL), errno included, as the
 * original library. SPDX-License-Identifier: MIT */
#include <stdlib.h>

double atof(const char *nptr)
{
    return strtod(nptr, (char **)0);
}
