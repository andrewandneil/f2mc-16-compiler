/* a parameter read three times or more, plainly and through casts, in a
 * function without calls: kept whole; registers by deref at 0 (NOPMIXC,
 * NOPNARST, NOPPAFTI, NOPINLOW) */
struct st { int no; char *b; int n; char f; char g; };
int ga, gb, gc, gd;
void ye1(struct st *f, int k) { f->n = k; f->no = k; f->f = k; }
void ye2(struct st *f, int k) { if (k & 1) f->n = 0; else if (k) f->n = 1; else f->no = k; }
void ye3(struct st *f, int k) { if (k & 1) { if (f->b) f->n = 0; else if (k) f->n = 1; } else f->no = k; }
void ye4(struct st *f, int k) { if (k & 1) { if (f->b) f->n = 0; else f->n = k; } else f->no = k; }
void ye5(struct st *f, int k) { if (k & 1) { if (f->n) f->n = 0; else f->n = k; } else f->no = k; }
void ye6(int *f, int k) { if (k & 1) { if (*f) *f = 0; else *f = k; } else f[1] = k; }
void ye7(struct st *f, int k) { if (f->b) { if (k) f->n = 0; else f->n = 1; } else f->no = k; }
void ye8(struct st *f, int k) { if (k & 1) { if (f->b) f->n = 0; else if (k) f->n = 1; } else f->no = 2; }
void ym1(struct st *f, int k) { f->n = k; f->f = k; f->g = k; }
void ym2(struct st *f, int k) { f->n = k; f->no = k; f->f = k; }
void ym3(struct st *f, int k) { f->f = k; f->g = k; f->n = k; f->no = k; }
void ym4(struct st *f, int k) { f->n = k; f->f = k; }
void ym5(struct st *f, int k) { f->f = k; f->n = k; f->g = k; }
void ym6(struct st *f, int k) { f->n = k; f->no = k; f->n = k; }
void ym7(int *p, int k) { p[0] = k; p[1] = k; p[2] = k; }
void ym8(int *p, char *q, int k) { p[0] = k; p[1] = k; *q = k; }
void yh1(struct st *f, int k) { f->n = k; f->no = k; }
void yh2(struct st *f, int k) { f->n = k; f->no = k; f->f = k; }
void yh3(struct st *f, int k) { f->n = k; f->no = k; f->f = k; f->b = 0; }
void yh6(int *p, int k) { p[0] = k; p[1] = k; p[2] = k; }
void yh7(struct st *f, int k) { f->n = k; f->no = k; f->f = k; ga = 1; }
void yh8(struct st *f, int k) { f->n = k; f->no = k; f->n = k; }
void yq0(struct st *f, int k) { f->n = k; f->n = k; }
void yq1(struct st *f, int k) { f->n = k; f->f = k; }
void yq2(struct st *f, int k) { f->n = k; f->g = k; }
void yq3(struct st *f, int k) { f->f = k; f->f = k; }
void yq4(struct st *f, int k) { f->f = k; f->no = k; }
void yq5(struct st *f, int k) { f->no = k; f->n = k; }
void yq6(struct st *f, int k) { f->no = k; f->f = k; }
void yq7(struct st *f, int k) { f->no = k; f->no = k; }
void yq8(struct st *f, int k) { f->no = k; f->g = k; }
void yq9(struct st *f, int k) { f->g = k; f->n = k; }
void yq10(struct st *f, int k) { f->g = k; f->no = k; }
