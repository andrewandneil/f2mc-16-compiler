/* a kept test value read through a pointer variable at no displacement:
   the value in RW0, the pointer read into RW1 (NOCTD0, NOCTD0R) */
struct st { int no; char *b; int n; char f; };
int *gp; struct st *gq;
void pd1(int *p) { if (*p) (*p)--; }
void pd2(struct st *f) { if (f->no) f->no--; }
void pd3(void) { if (*gp) (*gp)--; }
void pd4(void) { if (gq->no) gq->no--; }
void pd5(int *p) { if (*p > 2) (*p)--; }
void pd6(int *p) { if (*p) *p += 3; }
void pd7(int *p, int k) { if (*p) (*p)--; else *p = k; }
