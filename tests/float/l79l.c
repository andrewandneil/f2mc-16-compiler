/* #pragma inline: an inlined value tested, ZEXT / NEGW A (NOINLTEST) */
struct q { char *b; volatile unsigned short r; volatile unsigned short w; unsigned short sz; unsigned short m; };
unsigned char isf(struct q *d) { return d->w == d->sz; }
#pragma inline isf
unsigned char isg(struct q *d) { return d->w; }
#pragma inline isg
int gz;
int t1(struct q *d) { if (isf(d)) return 1; gz = 0; return 0; }
int t2(struct q *d) { if (isg(d)) return 1; gz = 0; return 0; }
int t3(struct q *d) { if (!isf(d)) return 1; gz = 0; return 0; }
void t4(struct q *d) { if (isf(d)) gz = 3; }
int t5(struct q *d) { return isf(d) ? 4 : 5; }
