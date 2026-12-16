/* the then arm stepping the word tested through a pointer, the else
   storing it: the value kept, one store at the join (NOCSEIFTE) */
struct st { int no; char *b; int n; char f; };
int gx, gy;
void sj1(int *p, int k) { if (*p) (*p)--; else *p = k; }
void sj2(int *p, int k, int c) { if (c) *p = 3; else *p = k; }
void sj3(int k, int c) { if (c) gx = 3; else gx = k; }
void sj4(int *p, int k) { if (*p) *p = *p - 1; else *p = k; }
void sj5(struct st *f, int k) { if (f->n) f->n--; else f->n = k; }
void sj6(int k) { if (gx) gx--; else gx = k; }
void sj7(int *p, int k) { if (*p) (*p)++; else *p = k; }
void sj8(int *p, int k) { if (*p) *p += 2; else *p = k; }
void sj9(int *p, int k) { if (*p > 3) (*p)--; else *p = k; }
