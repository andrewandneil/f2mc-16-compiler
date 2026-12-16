struct S { char c; float f; double d; int i; };
float gf[4] = { 3.19632296e-06f, 9.49f, (-46770.9274f), 20.96f };
double gd[4] = { 31.49, 26.59, 38.72, 4.64 };
float gff = 76.0f; double gdd = 36019.5057;
int gi = -6728; long gl = 474550236L; unsigned gu = 2252u; char gc = 80; unsigned char guc = 245; unsigned long gul = 3061441015UL;
struct S gs = { 3, 89629.282f, 1.38990028e-05, -99 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;
double gdd; float gff; unsigned gu; int gi;
double gdd; float gff; unsigned gu; int gi;
void b1(float a, double b) { gff = (pd[2] / ((ps->d * b) + a)); }
void b2(float a, double b) { gdd = (pd[2] / ((ps->d * b) + a)); }
void b3(float a, double b) { gdd = (pd[2] - ((ps->d * b) + a)); }
void b4(float a, double b) { gdd = (pd[2] / (b + a)); }
void b5(float a, double b) { gdd = (gd[2] / (b * b + a)); }
void b6(float a, double b) { gdd = (pd[2] * ((ps->d * b) + a)); }
void b7(float a, double b) { gdd = (ps->d / ((pd[1] * b) + a)); }
