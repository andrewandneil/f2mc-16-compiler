
struct S { char c; float f; double d; int i; };
float gf[4] = { 22.44f, 30.79f, 34.0f, (-721.071263f) };
double gd[4] = { 132.0, (-3.07866612e-06), 39.14, 33.72 };
float gff = 5.39035411e-07f; double gdd = 7.7;
int gi = -13918; long gl = -1570205899L; unsigned gu = 39309u; char gc = 0; unsigned char guc = 212; unsigned long gul = 3499007620UL;
struct S gs = { 3, (-439.211f), 27.78, 54 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;
void k1(float a, double b) { gff = gff * -b; }
double k2(float a, double b) { gdd = (double)gff * -b; return ((pf[1] * (b * a)) * b); }
double k3(float a, double b) { gff = gi * -b; return ((pf[1] * (b * a)) * b); }
double k4(float a, double b) { gff = gff * -(b*b); return ((pf[1] * (b * a)) * b); }
double k5(float a, double b) { gdd = gdd * -b; return ((pf[1] * (b * a)) * b); }
double k6(float a, double b) { gff = (float)(gdd * -b); return ((pf[1] * (b * a)) * b); }
double k7(float a, double b) { gi = gff * -b; return ((pf[1] * (b * a)) * b); }
double k8(float a, double b) { gff = -b * gff; return ((pf[1] * (b * a)) * b); }
double k9(float a, double b) { gff = b * -gdd; return ((pf[1] * (b * a)) * b); }
double k10(float a, double b) { gff = gff - b; return ((pf[1] * (b * a)) * b); }
double k11(float a, double b) { gff = gff * b; return ((pf[1] * (b * a)) * b); }
double k12(float a, double b) { gdd = gff * -b; return ((pf[1] * (b * a)) * b); }
