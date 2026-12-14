struct S { char c; float f; double d; int i; } gs, *ps;
void z1(double b, int k) { gs.d = ((ps->f * (b - b)) * ((double)k)); }
void z2(double b, int k) { gs.d = (ps->f * (b - b)); }
void z3(double b, int k) { gs.d = (0.0 * ((double)k)); }
void z4(double b, int k) { float x1 = b; x1 = 2.0f; }
double *pd;
long z5(float a, double b, int k) { int j; double x0 = b; float x1 = b; x1 = ((float)(pd[2] - ((double)69))); return ((long)((float)k)); }
void z6(double b) { float x1 = b; }
void z7(double b) { double x1 = b; x1 = 2.0; }
