struct S { int i; double d; long t; } *pa[4];
struct S *q;
long *lq;
void x1(int i) { q = pa[i] + 1; }
void x2(int i) { lq = &pa[i]->t; }
