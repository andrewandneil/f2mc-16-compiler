
struct S { char c; float f; double d; int i; };
float gf[4] = { 22.44f, 30.79f, 34.0f, (-721.071263f) };
double gd[4] = { 132.0, (-3.07866612e-06), 39.14, 33.72 };
float gff = 5.39035411e-07f; double gdd = 7.7;
int gi = -13918; long gl = -1570205899L; unsigned gu = 39309u; char gc = 0; unsigned char guc = 212; unsigned long gul = 3499007620UL;
struct S gs = { 3, (-439.211f), 27.78, 54 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;
double h1(float a, double b, int k) { gff *= b; return ((pf[1] * (b * a)) * b); }
double h2(float a, double b, int k) { gdd *= -b; return ((pf[1] * (b * a)) * b); }
double h3(float a, double b, int k) { gff = gff * -b; return ((pf[1] * (b * a)) * b); }
double h4(float a, double b, int k) { gff *= -gdd; return ((pf[1] * (b * a)) * b); }
double h5(float a, double b, int k) { gff += -b; return ((pf[1] * (b * a)) * b); }
double h6(float a, double b, int k) { gff = -b; return ((pf[1] * (b * a)) * b); }
double h7(float a, double b, int k) { gff *= (-b); return pf[1] * b + (double)a * gdd; }
double h8(float a, double b, int k) { gff *= (-b); gdd = (double)a * b; return pf[1] * b * (double)a; }
