/* ctype.h: character handling (C90 7.3).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * The interface follows the one programs built with fcc907s expect; see
 * asm/LIB-NOTES.md. The macros look characters up in _ctable, which has
 * one entry for EOF (-1) and one for each unsigned char value. */

#ifndef __CTYPE_H__
#define __CTYPE_H__

extern const unsigned char _ctable[];

/* class bits of a _ctable entry */
#define _CUPPER   0x80   /* A-Z */
#define _CLOWER   0x40   /* a-z */
#define _CDIGIT   0x20   /* 0-9 */
#define _CHEX     0x10   /* A-F a-f */
#define _CCTRL    0x08   /* control characters */
#define _CSPACE   0x04   /* white space */
#define _CPUNCT   0x02   /* punctuation */
#define _CSP      0x01   /* the space character */
#define _CALNUM   0xe0   /* _CUPPER | _CLOWER | _CDIGIT */
#define _CALPHA   0xc0   /* _CUPPER | _CLOWER */
#define _CGRAPH   0xe2   /* _CALNUM | _CPUNCT */
#define _CPRINT   0xe3   /* _CGRAPH | _CSP */
#define _CXDIGIT  0x30   /* _CDIGIT | _CHEX */

extern int isalnum(int);
extern int isalpha(int);
extern int iscntrl(int);
extern int isdigit(int);
extern int isgraph(int);
extern int islower(int);
extern int isprint(int);
extern int ispunct(int);
extern int isspace(int);
extern int isupper(int);
extern int isxdigit(int);
extern int tolower(int);
extern int toupper(int);

#define isalnum(c)  (_ctable[(c)+1] & _CALNUM)
#define isalpha(c)  (_ctable[(c)+1] & _CALPHA)
#define iscntrl(c)  (_ctable[(c)+1] & _CCTRL)
#define isdigit(c)  (_ctable[(c)+1] & _CDIGIT)
#define isgraph(c)  (_ctable[(c)+1] & _CGRAPH)
#define islower(c)  (_ctable[(c)+1] & _CLOWER)
#define isprint(c)  (_ctable[(c)+1] & _CPRINT)
#define ispunct(c)  (_ctable[(c)+1] & _CPUNCT)
#define isspace(c)  (_ctable[(c)+1] & _CSPACE)
#define isupper(c)  (_ctable[(c)+1] & _CUPPER)
#define isxdigit(c) (_ctable[(c)+1] & _CXDIGIT)
/* these evaluate their argument more than once */
#define tolower(c)  (isupper(c)?(c)-'A'+'a':(c))
#define toupper(c)  (islower(c)?(c)-'a'+'A':(c))

#endif /* __CTYPE_H__ */
