struct S { char c; float f; double d; int i; } gs; double gd[4]; float gff, gf[4]; double *pd; char gc;
float r1(float a, double b, int k) { return (((b * gd[(k + 1) & 3]) + (gff * (float)gs.i)) + (gff * ((float)a))); }
float r2(float a, double b, int k) { return ((b * gd[(k + 1) & 3]) + (gff * (float)gs.i)); }
float r3(float a, double b, int k) { return ((b + (gff * (float)gs.i)) + (gff * a)); }
void r4(float a, double b, int k) { int j; for (j = 0; j < 3; j++) { gc = ((*pd / b) * ((float)gf[1])); } }
float r5(float a, double b, int k) { float x1 = a; x1 -= ((a * gd[(k + 1) & 3]) / a); return x1; }
