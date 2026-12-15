/* stdio.h: input/output (C90 7.9).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 * The streams sit on the low-level read/write/open/close/lseek functions,
 * which the program supplies for its hardware (asm/LIB-NOTES.md,
 * "Low-level I/O"). The FILE layout and the _ptr_file table follow the
 * ones programs built with fcc907s expect. */

#ifndef __STDIO_H__
#define __STDIO_H__

#include <stddef.h>
#include <stdarg.h>

#if !defined(EOF)
#define EOF -1
#endif

#if !defined(SEEK_SET)
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#endif

typedef struct _FILE {
    int   no;           /* file descriptor */
    char  inf, pad;     /* state flags */
    char  *bptr;        /* buffer */
    int   bsize;        /* buffer size */
    char  *cptr;        /* next character in the buffer */
    int   rs;           /* characters left in the buffer */
} FILE;

typedef long int fpos_t;

/* the stream table: stdin, stdout and stderr are its first three entries */
typedef struct {
    int   info1;
    int   NumberofStream;
    FILE  *StreamArea;
} _PTRFILE;

#define _IONBF   0
#define _IOLBF   1
#define _IOFBF   2
#define BUFSIZ   512

#define stdin    (_ptr_file->StreamArea)
#define stdout   (_ptr_file->StreamArea+1)
#define stderr   (_ptr_file->StreamArea+2)

extern int      putchar(int);
extern int      putc(int, FILE*);
extern int      getchar(void);
extern int      getc(FILE*);
extern int      fclose(FILE*);
extern int      fflush(FILE*);
extern FILE     *fopen(const char*, const char*);
extern FILE     *freopen(const char*, const char*, FILE*);
extern void     setbuf(FILE*, char*);
extern int      setvbuf(FILE*, char*, int, size_t);
extern int      fprintf(FILE*, const char*, ...);
extern int      fscanf(FILE*, const char*, ...);
extern int      printf(const char*, ...);
extern int      scanf(const char*, ...);
extern int      sprintf(char*, const char*, ...);
extern int      sscanf(const char*, const char*, ...);
extern int      vfprintf(FILE*, const char*, va_list);
extern int      vprintf(const char*, va_list);
extern int      vsprintf(char*, const char*, va_list);
extern int      fgetc(FILE*);
extern char     *fgets(char*, int, FILE*);
extern int      fputc(int, FILE*);
extern int      fputs(const char*, FILE*);
extern char     *gets(char*);
extern int      puts(const char*);
extern int      ungetc(int, FILE*);
extern size_t   fread(void*, size_t, size_t, FILE*);
extern size_t   fwrite(const void*, size_t, size_t, FILE*);
extern int      fgetpos(FILE*, fpos_t*);
extern int      fseek(FILE*, long int, int);
extern int      fsetpos(FILE*, const fpos_t*);
extern long int ftell(FILE*);
extern void     rewind(FILE*);
extern void     clearerr(FILE*);
extern int      feof(FILE*);
extern int      ferror(FILE*);

#define putchar(c)       fputc(c, stdout)
#define putc(c, stream)  fputc(c, stream)
#define getchar()        fgetc(stdin)
#define getc(stream)     fgetc(stream)

extern _PTRFILE *_ptr_file;

#endif /* __STDIO_H__ */
