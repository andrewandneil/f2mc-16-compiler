/* a while test reading a word through a member or a pointer, the body
   stepping it first: the value kept from the test (-O 1, -K SIZE;
   NOCSEWT); a body entered only from the test, its value still in A
   (NOLOOPA) */
struct st { int no; char *b; int n; char f; };
int gx; char gc; struct st gs; int *gp;
void wc1(struct st *f) { while (f->n) f->n--; }
void wc2(void) { while (gx) gx--; }
void wc3(int *p) { while (*p) (*p)--; }
void wc4(struct st *f) { while (f->n) f->n -= 2; }
void wc5(struct st *f) { while (f->n) f->n++; }
void wc6(void) { while (gs.n) gs.n--; }
void wc7(struct st *f) { while (f->f) f->f--; }
void wc8(struct st *f) { while (f->n) { f->n--; gx++; } }
void wc9(struct st *f) { while (f->n > 3) f->n--; }
void wc10(struct st *f) { while (f->n) f->no = f->n - 1; }
void wc11(void) { while (*gp) (*gp)--; }
void wc12(struct st *f) { while (f->n) --f->n; }
void wc13(struct st *f) { do f->n--; while (f->n); }
