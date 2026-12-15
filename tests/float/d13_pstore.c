float a, *pa;
struct S { int i; double d; float f; } s, *ps;
long la; struct L { int i; double d; long f; } *pl;
void f11(void) { a = s.f; ps->f = a; }
void f12(void) { pl->f = la; }
void f13(void) { ps->f = a; }
