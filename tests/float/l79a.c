/* + - & through pointers: a word less a word through the same pointer
   loaded once (NOSUBPP); a word and a byte: the byte first, the word the
   operand, negated for - (NOPPWB); -O 0 a byte less a byte: SUBW A, NEGW A
   (NOSUBPPB); -O 1 two bytes the general way, the left's pointer in RW4
   (NOPPBYTE1, NOT4PRE) */
struct ff { unsigned int s, m; unsigned char c, d; int k; signed char e; };
struct ff *gp;
struct fd { char *b; volatile unsigned int r; volatile unsigned int w; unsigned int s; unsigned int m; };
unsigned int ps1(struct ff *p) { return p->s - p->m; }
unsigned int ps2(struct ff *p, struct ff *q) { return p->s - q->m; }
unsigned int ps3(struct ff *p) { return p->c - p->d; }
int ps4(struct ff *p) { return p->k - p->s; }
unsigned int ps5(void) { return gp->s - gp->m; }
unsigned int ps6(struct ff *p) { return p->m - p->c; }
unsigned int ps7(struct ff *p, struct ff *q) { return p->c - q->d; }
int ps8(struct ff *p) { return p->s - p->m - 1; }
unsigned int pt1(struct ff *p) { return p->c + p->d; }
unsigned int pt2(struct ff *p) { return p->c - p->d; }
unsigned int pt3(struct ff *p) { return p->s - p->c; }
unsigned int pt4(struct ff *p) { return p->c - p->s; }
unsigned int pt5(struct ff *p) { return p->m + p->c; }
int pt6(struct ff *p) { return p->e - p->k; }
unsigned int pt7(struct ff *p, struct ff *q) { return p->s - q->c; }
unsigned int pt8(struct ff *p, struct ff *q) { return p->c - q->s; }
unsigned int pt9(struct ff *p) { return p->c & p->d; }
unsigned int pv7(struct fd *p) { return p->s - p->m; }
unsigned int pv7a(struct fd *p) { return p->s + p->m; }
unsigned int pv7b(struct fd *p) { return p->s & p->m; }
unsigned int pv7c(struct fd *p) { return p->m - p->s; }
