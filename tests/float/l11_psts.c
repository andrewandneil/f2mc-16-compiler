struct S { int i; long l; float f; } *ps, s;
long a; float fa; int ia; long *pl;
void f1(long x) { ps->l = x; }
void f2(void) { ps->l = 5; }
void f3(void) { ps->l = 0; }
void f4(float x) { ps->f = x; }
void f5(void) { ps->f = 1.5f; }
void f6(void) { ps->l = *pl; }
void f7(struct S *q) { q->l = a; }
void f8(struct S *q, long x) { q->l = x + 1; }
void f9(void) { ps->l = ps->l + 1; }
void f10(void) { ps->l = -a; }
