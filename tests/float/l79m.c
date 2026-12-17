/* a member of a pointer parameter read twice in plain statements: read
   once into a temporary (pmem2.rs: NOPMEM2, NOPMLOW) */
struct q { unsigned char *b; volatile unsigned short r; volatile unsigned short w; unsigned short sz; unsigned short m; };
unsigned char m1(struct q *d) { unsigned short i; unsigned char it; i = d->r; it = d->b[i & (d->m >> 1)]; i = (i + 1) & d->m; d->r = i; return it; }
unsigned short m2(struct q *d) { unsigned short i; i = d->r; i = (i & (d->m >> 1)) + ((i + 1) & d->m); return i; }
unsigned short m3(struct q *d, unsigned short i) { unsigned short a = i & d->m; unsigned short b = (i + 1) & d->m; return a + b; }
unsigned short m4(struct q *d, unsigned short i) { unsigned short a = i & d->sz; unsigned short b = (i + 1) & d->m; return a + b; }
void m5(struct q *d) { unsigned short i; unsigned char it; i = d->r; it = d->b[i & d->m]; i = (i + 1) & d->m; d->r = i; d->b[0] = it; }
struct q3 { unsigned long *b; volatile unsigned short r; volatile unsigned short w; unsigned short sz; unsigned short m; };
unsigned long l3(struct q3 *d) { unsigned short i; unsigned long it; i = d->r; it = d->b[i & (d->m >> 1)]; i = (i + 1) & d->m; d->r = i; return it; }
