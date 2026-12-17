/* #pragma inline: an inlined value on the right made first (NOINLRFIRST),
   the parameter copy no bar to the leaf move (NOLEAFR4I), from -O 3 the
   caller's parameter read in place (NOINLPDIR) */
struct q { char *b; volatile unsigned short r; volatile unsigned short w; unsigned short sz; unsigned short m; };
unsigned char qu(struct q *d) { return (d->w - d->r) & d->m; }
#pragma inline qu
unsigned char k1(struct q *d) { return d->sz - qu(d); }
unsigned char k2(struct q *d) { return d->sz + qu(d); }
unsigned char k3(struct q *d) { return qu(d) == d->sz; }
int gk;
unsigned char k4(struct q *d) { return gk - qu(d); }
unsigned short qw(struct q *d) { return d->w - d->r; }
#pragma inline qw
unsigned short k5(struct q *d) { return d->sz - qw(d); }
int k6(struct q *d, int a) { return a - qu(d); }
