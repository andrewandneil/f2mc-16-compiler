struct S { int i; long l; float f; } *ps, s;
long a; float fa; int ia;
void f1(void) { ps->l = a; }
void f2(void) { ps->f = fa; }
void f3(void) { ps->i = ia; }
void f4(void) { a = s.l; ps->l = a; }
void f5(void) { fa = s.f; ps->f = fa; }
long la[4]; struct S *pps[2];
void f6(void) { ps->l = a + 1; }
void f7(void) { ps->l = la[ia]; }
void f8(void) { pps[ia]->l = a; }
void f9(void) { ps->f = fa * fa; }
void f10(long *pl) { *pl = a; }
