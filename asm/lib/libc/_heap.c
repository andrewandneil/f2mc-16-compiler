/* _heap: allocation and release of heap blocks (see _heap.h).
 * SPDX-License-Identifier: MIT */
#include <stdlib.h>
#include "_heap.h"

struct _hblock *_hrover;
char *_htop;
static char *brk;               /* end of the memory got from sbrk */

#define END(b) ((char *)(b) + _HHDR + (b)->size)

/* Gives size data bytes (a multiple of _HUNIT, at least _HUNIT), or NULL. */
void *_halloc(unsigned int size)
{
    struct _hblock *p, *prevp, *nb, *hi = NULL;
    unsigned int rest;
    char *m;

    if (_hrover != NULL) {
        prevp = _hrover;
        p = prevp->next;
        for (;;) {
            if (p->size >= size) {
                rest = p->size - size;
                if (rest >= _HHDR + 2 * _HUNIT) {
                    nb = (struct _hblock *)((char *)p + _HHDR + size);
                    nb->size = rest - _HHDR;
                    if (p->next == p) {
                        nb->next = nb;
                        _hrover = nb;
                    } else {
                        nb->next = p->next;
                        prevp->next = nb;
                        _hrover = prevp;
                    }
                    p->size = size;
                } else if (p->next == p) {
                    _hrover = NULL;
                } else {
                    prevp->next = p->next;
                    _hrover = prevp;
                }
                return (char *)p + _HHDR;
            }
            if (p == _hrover)
                break;
            prevp = p;
            p = p->next;
        }
        /* after the heap grows the search continues from the highest
           free block */
        while (p->next > p)
            p = p->next;
        hi = p;
    }
    /* nothing fits: take memory at the top of the heap */
    if (_htop == NULL)
        _htop = brk = sbrk(0);
    if ((unsigned int)(brk - _htop) < size + _HHDR) {
        m = sbrk((int)(size + _HHDR - (unsigned int)(brk - _htop)));
        if (m == (char *)-1)
            return NULL;
        brk = _htop + size + _HHDR;
    }
    if (hi != NULL)
        _hrover = hi;
    m = _htop;
    _htop += size + _HHDR;
    ((struct _hblock *)m)->size = size;
    return m + _HHDR;
}

/* Puts a block back in the free list, joining it to free neighbours; a
   free block at the top of the heap goes back to the unused memory. */
void _hrelease(struct _hblock *b)
{
    struct _hblock *q, *up;
    /* nx: fcc907 miscompiles p->m = c ? x : y with far data (LIB-NOTES.md) */
    struct _hblock *nx;

    if (_hrover == NULL) {
        if (END(b) == _htop) {
            _htop = (char *)b;
            return;
        }
        b->next = b;
        _hrover = b;
        return;
    }
    /* q: the free block before b in address order (circularly) */
    for (q = _hrover; ; q = q->next) {
        if (q < b && b < q->next)
            break;
        if (q >= q->next && (b > q || b < q->next))
            break;
    }
    up = q->next;
    if (END(b) == (char *)up) {
        b->size += _HHDR + up->size;
        nx = up->next == up ? b : up->next;
        b->next = nx;
        if (q == up)
            q = b;
        if (_hrover == up)
            _hrover = b;
    } else {
        b->next = up;
    }
    if (q != b && END(q) == (char *)b) {
        q->size += _HHDR + b->size;
        nx = b->next == b ? q : b->next;
        q->next = nx;
        if (_hrover == b)
            _hrover = q;
        b = q;
    } else if (q != b) {
        q->next = b;
    }
    if (END(b) == _htop) {
        /* b is the highest free block: unlink it */
        _htop = (char *)b;
        if (b->next == b) {
            _hrover = NULL;
        } else {
            for (q = b; q->next != b; q = q->next)
                ;
            q->next = b->next;
            if (_hrover == b)
                _hrover = q;
        }
    }
}
