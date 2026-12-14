struct S { int i; double d; float f; } s, *ps;
double *px, arr[4], gd; int i; unsigned gu; float hf;
double fd(float, float, int);
void f1(void) { ps->d = 2.0; }
void f2(void) { arr[i] = 3.0; }
void f3(void) { *px = 0; }
void f4(void) { s.d = 1.0; }
void f5(void) { ps->d = -1.0; }

void f7(float a, int k) { gd = fd(a, a, k); }

