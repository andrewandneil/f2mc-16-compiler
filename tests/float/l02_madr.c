struct T { long a, b; } t;
struct S { int i; double d; struct T t; } s, *ps, sa[4], *pa[4];
struct T *q; long *lq;
void v1(int i) { q = &sa[i].t; }
void v2(int i) { q = &pa[i]->t; }
void v3(struct S *p) { q = &p->t; }
void v4(void) { struct S l; q = &l.t; }
void v5(void) { q = &(ps + 1)->t; }
void v6(void) { q = &ps->t + 1; }
void v7(void) { q = &sa[2].t; }
void v8(void) { struct S *p = ps; q = &p->t; lq = &p->t.b; }
void v9(void) { q = &ps[1].t; }
void v10(void) { q = (struct T *)&ps->d; }
void v11(void) { q = &ps->t; q->b = 3; }
void w1(void) { q = &s.t; }
void w2(void) { q = &ps->t; }
void w3(void) { lq = &s.t.b; }
void w4(void) { lq = &ps->t.b; }
void w5(void) { ps->t.b = 5; }
