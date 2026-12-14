struct S { int i; long l; } *ps; int fi(void); unsigned fu(void); long *pl;
void f1(void) { ps->l = fi(); }
void f2(void) { ps->l = fu(); }
void f3(void) { *pl = fi(); }
