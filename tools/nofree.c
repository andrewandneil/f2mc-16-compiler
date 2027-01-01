/* LD_PRELOAD allocator that never frees: no address is ever reused. */
#define _GNU_SOURCE
#include <stddef.h>
#include <string.h>
#include <sys/mman.h>
#include <errno.h>
static char *cur, *end;
static void *chunk(size_t n, size_t al) {
    size_t need = n + 16 + al;
    if (!cur || (size_t)(end - cur) < need) {
        size_t sz = need > (64u << 20) ? need : (64u << 20);
        char *p = mmap(0, sz, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (p == MAP_FAILED) return 0;
        cur = p; end = p + sz;
    }
    char *p = cur + 16;
    if (al > 16) p = (char *)(((size_t)p + al - 1) & ~(al - 1));
    ((size_t *)p)[-1] = n;
    cur = p + ((n + 15) & ~(size_t)15);
    return p;
}
void *malloc(size_t n) { return chunk(n, 16); }
void free(void *p) { (void)p; }
void *calloc(size_t a, size_t b) { return chunk(a * b, 16); } /* mmap memory is zero */
void *realloc(void *p, size_t n) {
    void *q = chunk(n, 16);
    if (p && q) { size_t o = ((size_t *)p)[-1]; memcpy(q, p, o < n ? o : n); }
    return q;
}
int posix_memalign(void **r, size_t al, size_t n) { *r = chunk(n, al); return *r ? 0 : ENOMEM; }
void *aligned_alloc(size_t al, size_t n) { return chunk(n, al); }
void *memalign(size_t al, size_t n) { return chunk(n, al); }
size_t malloc_usable_size(void *p) { return ((size_t *)p)[-1]; }
