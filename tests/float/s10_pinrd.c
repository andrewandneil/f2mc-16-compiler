struct S { char c; float f; double d; int i; };
float gf[4]; float *pf = &gf[1]; struct S gs; struct S *ps = &gs;
double *pd;
void f0(double b) { ps->f *= (b * ((float)pf[1])); }
void f1(float a) { ps->f += a * pf[2]; }
void f2(double b) { ps->d -= b * pd[1]; }
void f3(float a) { *pf *= a + ps->f; }
void f4(float a) { ps->f += a; }
void f5(float a) { ps->f += gf[1] * a; }
void f6(float a) { ps->f *= *pf; }
void f7(float a) { ps->f -= (float)gs.i; }
