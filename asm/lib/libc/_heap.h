/* _heap.h: the heap shared by malloc, free, realloc and calloc.
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT
 *
 * Memory comes from sbrk. Each block starts with a word holding the size
 * of its data in bytes (even, at least 2). Free blocks form a circular
 * list in address order, the next block's address in their first data
 * word. A search starts at the block after the rover (_hrover) and takes
 * the first block that is big enough, splitting it when the rest would
 * hold at least 4 data bytes; the rover is left at the block before the
 * one taken. When nothing fits, the block comes from the top of the heap
 * and the rover moves to the highest free block. A block freed at the
 * top of the heap goes back to the unused memory there. These rules come
 * from probes of the original library (asm/LIB-NOTES.md). */
#include <stddef.h>

struct _hblock {
    unsigned int size;          /* data bytes */
    struct _hblock *next;       /* free blocks only */
};

#define _HHDR 2                 /* the size word */

extern struct _hblock *_hrover;     /* NULL: no free block */
extern char *_htop;                  /* the top of the heap */
extern void *_halloc(unsigned int size);
extern void _hrelease(struct _hblock *b);
extern char *sbrk(int);
