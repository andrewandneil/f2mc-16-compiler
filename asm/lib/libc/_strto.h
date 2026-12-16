/* _strto.h: the common part of strtol and strtoul.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT */
#define _STRTO_NEG 1    /* a minus sign was read */
#define _STRTO_OVF 2    /* the magnitude does not fit in unsigned long */

extern unsigned long _strto(const char *nptr, char **endptr, int base, int *flags);
