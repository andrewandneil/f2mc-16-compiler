double *px; double fd(float, float, int);
void f6(float a, int k) { *px = fd(a, a, k); }
struct S { int i; double d; } *ps;
void f9(float a, int k) { ps->d = fd(a, a, k); }
void f10(float a, int k) { ps->d = gd2(); }
double gd2(void);
