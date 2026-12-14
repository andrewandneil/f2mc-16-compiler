double x, y, *px; float a, *pa;
struct S { int i; double d; float f; } s, *ps;
double arr[4];
void f1(void) { x = y; }
void f2(void) { double t; t = x; y = t; }
void f3(double p) { x = p; }
void f4(void) { x = *px; }
void f5(void) { *px = x; }
void f6(void) { s.d = x; }
void f7(void) { x = ps->d; }
void f8(int i) { x = arr[i]; }
void f9(int i) { arr[i] = x; }
void f10(void) { x = y = 0; }
void f11(void) { a = s.f; ps->f = a; }
void f12(void) { double t = 1.0; x = t; }
