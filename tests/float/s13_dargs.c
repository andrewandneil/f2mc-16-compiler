struct S { char c; float f; double d; int i; }; struct S *ps; double *pd; float gf[4]; long gl;
float f2(float a, double b, int k);
void g1(double b) { gf[3] = f2(ps->d, *pd, (int)(b / (double)gl)); }
void g2(double b) { gf[3] = f2(*pd, ps->d, (int)b); }
void g3(double b) { gf[3] = f2(b, *pd, (int)b); }
void g4(double b) { gf[3] = f2(ps->d, b, (int)(b / (double)gl)); }
void g5(double b, double c) { gf[3] = f2(b * c, *pd, 3); }
