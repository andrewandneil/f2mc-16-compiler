double x, y, *px, arr[4]; int i;
struct S { int i; double d; } s, *ps, sa[3];
void f1(void) { x = s.d + y; }
void f2(void) { x = ps->d + y; }
void f3(void) { x = *px + y; }
void f4(void) { x = arr[i] + y; }
void f5(void) { s.d = x + y; }
void f6(void) { ps->d = x + y; }
void f7(void) { *px = x + y; }
void f8(void) { arr[i] = x + y; }
void f9(double p) { double t; t = p + x; x = t * p; }
void f10(void) { sa[i].d = x + y; }
void f11(double *p) { *p = x + y; x = *p + y; }
void f12(void) { x = arr[2] + y; arr[1] = x * y; }
void f13(void) { s.d = 1.0; ps->d = 2.0; *px = 0; arr[i] = 3.0; }
void f14(double *p) { p[1] = x; x = p[2]; }
