struct S { int i; long l; float f; } *ps, s;
long a; float fa; int ia;
void f1(float x) { ps->f = x * x; }
void f2(void) { ps->l = a * a; }
void f3(float x) { ps->f = x + fa; }
void f4(void) { ps->l = a / ia; }
void f5(long x) { ps->l = x + 1; }
void f6(void) { ps->f = (float)ia; }
void f7(void) { ps->l = ia; }
void f8(void) { ps->l = a + a; }
