double x, y, z, *gp; struct S { int i; double d; } s, *ps;
void f1(double *p) { *p = x + y; x = *p + y; }
void f2(void) { s.d = x + y; x = s.d + y; }
void f3(void) { z = x + y; x = z + y; }
void f4(void) { *gp = x + y; x = *gp + y; }
void f5(void) { ps->d = x + y; x = ps->d + y; }
void f6(double *p) { *p = x + y; y = 1.0; x = *p + y; }
void f7(double *p) { *p = x; x = *p + y; }
void f8(double *p) { *p = x + y; z = *p; }
void f9(double *p) { *p = x + y; x = y + *p; }
void f10(double *p, double *q) { *p = x + y; *q = *p; }
