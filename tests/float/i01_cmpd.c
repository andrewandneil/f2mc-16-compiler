long *pl, g; int *pi, gi; long f(void);
void f1(void) { *pl += g * 3; }
void f2(void) { *pl = *pl * g; }
void f3(void) { *pi += gi / 3; }
void f4(void) { *pl /= g; }
float *pf, gf;
void f5(void) { *pf *= gf; }
void f6(void) { *pf = *pf * gf; }
struct S { int a; long l; } *ps;
void f7(void) { ps->l *= g; }
void f8(void) { ps->l /= g; }
void f9(void) { *pl %= g; }
void f10(void) { *pl *= g; }
