struct S { char c; float f; double d; int i; };
float gf[4] = { 3.19632296e-06f, 9.49f, (-46770.9274f), 20.96f };
double gd[4] = { 31.49, 26.59, 38.72, 4.64 };
float gff = 76.0f; double gdd = 36019.5057;
int gi = -6728; long gl = 474550236L; unsigned gu = 2252u; char gc = 80; unsigned char guc = 245; unsigned long gul = 3061441015UL;
struct S gs = { 3, 89629.282f, 1.38990028e-05, -99 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;
double gdd; float gff; unsigned gu; int gi;
double gdd; float gff; unsigned gu; int gi; long gl;
double c1(float a, double b) { return (pd[2] / ((ps->d * b) + a)); }
void c2(float a, double b) { gi = (pd[2] / ((ps->d * b) + a)); }
void c3(float a, double b) { gff = (pd[2] - ((ps->d * b) + a)); }
void c4(float a, double b) { gff = (pd[2] / (b + a)); }
void c5(float a, double b) { gff = (pd[2] * ((ps->d * b) + a)); }
void c6(float a, double b) { if (pd[2] / ((ps->d * b) + a)) gi = 1; }
void c7(float a, double b) { gl = (pd[2] / ((ps->d * b) + a)); }
void c8(float a, double b) { gff = (ps->d / (b * b + a)); }
