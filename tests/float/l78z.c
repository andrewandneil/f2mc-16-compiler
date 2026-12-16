/* volatile word operands: the left volatile too, read first, the right
   read into a register (NOVOLOPRL, NOVOLOPR0); a parameter's stand-in in
   RW0 moved to RW4 with the scratch (NOLEAFR4P); a parameter copied
   direct when a register is loaded through it next (NOPDRM) */
struct fd { char *b; volatile unsigned int r; volatile unsigned int w; unsigned int s; unsigned int m; };
struct fd gfd;
volatile unsigned int ga, gb;
unsigned int gn;
__io volatile unsigned int IO_A;
__io unsigned int IO_B;
struct s2 { volatile unsigned int r, w; } gs;
unsigned char zv1(struct fd *p) { return (p->w - p->r) & p->m; }
unsigned int zv2(struct fd *p) { return p->w - p->r; }
unsigned int zv3(struct fd *p) { return p->w + p->r; }
unsigned int zv4(struct fd *p) { return p->s - p->r; }
unsigned int zv5(struct fd *p) { return p->w & p->r; }
int zv6(struct fd *p) { return p->w == p->r; }
unsigned int zv7(struct fd *p) { return p->s - p->m; }
unsigned int zv8(void) { return gfd.w - gfd.r; }
unsigned int zv9(struct fd *p, unsigned int k) { return k - p->r; }
unsigned int zv10(struct fd *p) { return p->r - 1; }
unsigned int zv11(struct fd *p) { return p->m - p->w; }
unsigned int zv12(struct fd *p) { return p->w | p->r; }
unsigned int zv13(struct fd *p) { return p->w ^ p->r; }
unsigned int gn;
unsigned int zg1(void) { return ga - gb; }
unsigned int zg2(void) { return gn - gb; }
unsigned int zg3(void) { return gn + IO_A; }
unsigned int zg4(void) { return gn & IO_B; }
unsigned int zg5(void) { return gs.w - gs.r; }
unsigned int zg6(unsigned int k) { return k - gb; }
unsigned int zg7(void) { return gn + gb; }
unsigned int zg8(void) { return gs.w + gn; }
unsigned int zr1(struct fd *p) { return (p->s - p->r) & p->m; }
unsigned int zr2(struct fd *p) { return (p->w - p->r) & p->m; }
unsigned int zr3(struct fd *p) { return (p->w + p->r) | p->m | p->s; }
unsigned int zr4(struct fd *p, unsigned int k) { return (p->w - p->r) & p->m & k; }
