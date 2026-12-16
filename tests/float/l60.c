struct S { char c; float f; double d; int i; };
float gf[4] = { 3.19632296e-06f, 9.49f, (-46770.9274f), 20.96f };
double gd[4] = { 31.49, 26.59, 38.72, 4.64 };
float gff = 76.0f; double gdd = 36019.5057;
int gi = -6728; long gl = 474550236L; unsigned gu = 2252u; char gc = 80; unsigned char guc = 245; unsigned long gul = 3061441015UL;
struct S gs = { 3, 89629.282f, 1.38990028e-05, -99 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;
double gdd; float gff; unsigned gu; int gi;
void a1(float a, double b, double x1) { ps->d = (((double)(b / gd[1])) / (((float)gs.i) * (x1 * b))); }
void a2(float a, double b) { gd[2] = ((-194.0) / ((gs.f - b) / (b / (float)gi))); }
void a3(float a, double b, int k) { gdd += ((gs.f - a) * ((float)guc * (float)k)); }
void a4(float a, double b) { gff = (pd[2] / ((ps->d * b) + a)); }
void a5(float a, double b, int k) { gu = ((a - 255.0) * ((float)k / a)); }
void a6(float a, double b) { ps->d = (b / gd[1]) / ((double)gs.i * b); }
void a7(float a, double b, double c) { ps->d = (b / gd[1]) / (c * b); }
void a8(float a, double b, double c) { ps->d = (b / c) / (gd[1] * b); }
