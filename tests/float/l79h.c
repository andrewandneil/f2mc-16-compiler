/* the arm's first statement storing elsewhere a value made from the
   word the test read: the value kept from the test (NOCSEIFRD) */
struct st { int no; char *b; int n; char f; };
struct st gs; int gx;
void ra1(struct st *f) { if (f->n) f->no = f->n - 1; }
void ra2(struct st *f) { if (f->n) f->no = f->n; }
void ra3(struct st *f) { if (f->n) f->no = f->n + 3; }
void ra4(struct st *f) { if (f->n) gx = f->n - 1; }
void ra5(struct st *f) { if (f->n > 2) f->no = f->n - 1; }
void ra6(void) { if (gs.n) gs.no = gs.n - 1; }
void ra7(struct st *f) { if (f->n) f->no = f->n * 2; }
void ra8(struct st *f) { if (f->n) { f->no = f->n - 1; gx = 1; } }
void rb1(struct st *f) { while (f->n) f->no = f->n - 1; }
void rb2(struct st *f) { while (f->n) f->no = f->n; }
void rb3(struct st *f) { while (f->n) gx = f->n + 1; }
void rb4(void) { while (gs.n) gs.no = gs.n - 1; }
void rb5(struct st *f) { while (f->n) { f->no = f->n - 1; gx++; } }
