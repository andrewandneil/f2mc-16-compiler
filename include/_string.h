/* _string.h: string functions with explicit __near or __far pointers.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * In a name, F or N gives the kind of each pointer argument: _strcpyFN
 * copies from a __far string to a __near one, _strlenF measures a __far
 * one. The set and order of the declarations follow the ones programs built
 * with fcc907s expect (asm/LIB-NOTES.md); _memcmpNF is in the library but
 * not declared here. */

#ifndef ___STRING_H__
#define ___STRING_H__

#include <stddef.h>

extern void __far *_memchrF(const void __far *, int, size_t);
extern int _memcmpFF(const void __far *, const void __far *, size_t);
extern void __far *_memcpyFF(void __far *, const void __far *, size_t);
extern void __far *_memmoveFF(void __far *, const void __far *, size_t);
extern void __far *_memsetF(void __far *, int, size_t);
extern char __far *_strcatFF(char __far *, const char __far *);
extern char __far *_strchrF(char const __far *, int);
extern int _strcmpFF(const char __far *, const char __far *);
extern char __far *_strcpyFF(char __far *, const char __far *);
extern size_t _strcspnFF(const char __far *, const char __far *);
extern size_t _strlenF(const char __far *);
extern char __far *_strncatFF(char __far *, const char __far *, size_t);
extern int _strncmpFF(const char __far *, const char __far *, size_t);
extern char __far *_strncpyFF(char __far *, const char __far *, size_t);
extern char __far *_strpbrkFF(const char __far *, const char __far *);
extern char __far *_strrchrF(char const __far *, int);
extern size_t _strspnFF(const char __far *, const char __far *);
extern char __far *_strstrFF(const char __far *, const char __far *);

extern void __near *_memchrN(const void __near *, int, size_t);
extern int _memcmpNN(const void __near *, const void __near *, size_t);
extern void __near *_memcpyNN(void __near *, const void __near *, size_t);
extern void __near *_memmoveNN(void __near *, const void __near *, size_t);
extern void __near *_memsetN(void __near *, int, size_t);
extern char __near *_strcatNN(char __near *, const char __near *);
extern char __near *_strchrN(char const __near *, int);
extern int _strcmpNN(const char __near *, const char __near *);
extern char __near *_strcpyNN(char __near *, const char __near *);
extern size_t _strcspnNN(const char __near *, const char __near *);
extern size_t _strlenN(const char __near *);
extern char __near *_strncatNN(char __near *, const char __near *, size_t);
extern int _strncmpNN(const char __near *, const char __near *, size_t);
extern char __near *_strncpyNN(char __near *, const char __near *, size_t);
extern char __near *_strpbrkNN(const char __near *, const char __near *);
extern char __near *_strrchrN(char const __near *, int);
extern size_t _strspnNN(const char __near *, const char __near *);
extern char __near *_strstrNN(const char __near *, const char __near *);

extern int _memcmpFN(const void __near *, const void __far *, size_t);
extern void __near *_memcpyFN(void __near *, const void __far *, size_t);
extern void __far *_memcpyNF(void __far *, const void __near *, size_t);
extern void __near *_memmoveFN(void __near *, const void __far *, size_t);
extern void __far *_memmoveNF(void __far *, const void __near *, size_t);
extern char __near *_strcatFN(char __near *, const char __far *);
extern char __far *_strcatNF(char __far *, const char __near *);
extern int _strcmpFN(const char __near *, const char __far *);
extern int _strcmpNF(const char __far *, const char __near *);
extern char __near *_strcpyFN(char __near *, const char __far *);
extern char __far *_strcpyNF(char __far *, const char __near *);
extern size_t _strcspnFN(const char __near *, const char __far *);
extern size_t _strcspnNF(const char __far *, const char __near *);
extern char __near *_strncatFN(char __near *, const char __far *, size_t);
extern char __far *_strncatNF(char __far *, const char __near *, size_t);
extern int _strncmpFN(const char __near *, const char __far *, size_t);
extern int _strncmpNF(const char __far *, const char __near *, size_t);
extern char __near *_strncpyFN(char __near *, const char __far *, size_t);
extern char __far *_strncpyNF(char __far *, const char __near *, size_t);
extern char __near *_strpbrkFN(const char __near *, const char __far *);
extern char __far *_strpbrkNF(const char __far *, const char __near *);
extern size_t _strspnFN(const char __near *, const char __far *);
extern size_t _strspnNF(const char __far *, const char __near *);
extern char __near *_strstrFN(const char __near *, const char __far *);
extern char __far *_strstrNF(const char __far *, const char __near *);

#endif /* ___STRING_H__ */
