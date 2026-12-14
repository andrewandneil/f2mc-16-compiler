struct T { long a, b; } t, *pt, ta[4];
double x, *px, xa[4];
struct S { int i; double d; struct T t; } s, *ps;
void s1(void) { t = *pt; }
void s2(int i) { t = ta[i]; }
void s3(void) { t = ps->t; }
void s4(void) { t = s.t; }
void d1(void) { x = *px; }
void d2(int i) { x = xa[i]; }
void d3(void) { x = ps->d; }
void d4(void) { x = s.d; }
void d5(void) { *px = xa[1]; }
void d6(int i) { xa[i] = *px; }
void d7(void) { s.d = x; }
void d8(void) { ps->d = s.d; }
void d9(double *q) { x = *q; }
void d10(double *q) { *q = x; }
void d11(void) { double t2; t2 = *px; x = t2; }
void d12(void) { x = xa[2]; }
