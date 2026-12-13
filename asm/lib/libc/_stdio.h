/* _stdio.h: the stream layer shared by the stdio functions.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * FILE (stdio.h): no is the file number (-1: free), inf the state, bptr
 * and bsize the buffer, cptr the next character in it, and rs the number
 * of characters read into the buffer and not yet taken. An unbuffered
 * stream keeps a character pushed back by ungetc in rs, as 0xFF00 | c.
 * All of this, including the bits of inf, follows the original library
 * (asm/LIB-NOTES.md, "Streams"). */
#include <stdio.h>

#define _NSTREAM 20             /* streams in the stream area */

#define _FLBF   0x01            /* line buffered (_IOLBF) */
#define _FFBF   0x02            /* fully buffered (_IOFBF) */
#define _FMODE  0x03            /* buffering: 0 is _IONBF */
#define _FERR   0x04            /* error indicator */
#define _FEOF   0x08            /* end-of-file indicator */
#define _FDIRTY 0x10            /* the buffer holds output not yet written */
#define _FMYBUF 0x20            /* the buffer was allocated by the library */

#define _FPUSHED 0xFF00         /* rs of an unbuffered stream with a pushed-back character */

extern FILE _streams[_NSTREAM];
extern int _fmode(const char *mode);
extern int _fwflush(FILE *f);
extern int _fsetup(FILE *f, int fd);

/* low-level functions (FccE 8.5) */
extern int open(char *, int, int);
extern int close(int);
extern int read(int, char *, int);
extern int write(int, char *, int);
extern long lseek(int, long, int);
extern int isatty(int);
