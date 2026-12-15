struct S { char c; float f; double d; int i; }; float gf[4]; struct S *ps; double *pd;
double f0(float a, double b, int k); int fi(int);
void g1(double b, int k) { ps->d = f0(b, b, (int)(2.0f - gf[k & 3])); }
void g2(double b, int k) { ps->d = f0(b, b, fi(k)); }
void g3(double b, int k) { *pd = f0(b, b, fi(k)); }
void g4(double b, int k) { ps->d = f0(b, b, k); }
