/* _variant.h: pointer kinds for the string functions.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * Each string function is written once, with P1 and P2 for the kinds
 * (__near, __far or default) of its first and second pointer argument;
 * the build compiles it once per name in _string.h (strcpy, _strcpyNN,
 * _strcpyFF, _strcpyFN, _strcpyNF), defining NAME, P1 and P2. */
#ifndef P1
#define P1
#endif
#ifndef P2
#define P2
#endif
