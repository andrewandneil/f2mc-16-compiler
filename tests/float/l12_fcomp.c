struct S { int i; long l; float f; } *ps, s;
float fa, *pf; int ia;
void f1(float x) { ps->f += x; }
void f2(void) { ps->f -= fa; }
void f3(float x) { ps->f *= x * x; }
void f4(void) { ps->f /= 2.0f; }
void f5(struct S *q, float x) { q->f -= x; }
void f6(void) { ps->f += ia; }
void f7(void) { ps->f = ps->f - fa; }
void f8(void) { ps->f = fa - ps->f; }
