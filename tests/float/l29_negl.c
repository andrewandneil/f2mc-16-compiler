struct S { char c; float f; double d; int i; };
float gf[4] = { 18.98f, (-611186.772f), 10.0f, 17.48f };
double gd[4] = { 867.111, (-869.597), (-0.690624821), (-598.71) };
float gff = 134.0f; double gdd = 29372.813;
int gi = 19934; long gl = -1570591367L; unsigned gu = 63745u; char gc = -68; unsigned char guc = 27; unsigned long gul = 2302412788UL;
struct S gs = { 3, 20.28f, 26.67, 59 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;

float y3(float a) { return ((-a) - (ps->f - a)); }
float y5(float a) { return ((-a) - (gff - a)); }
float y6(float a) { return ((-a) - (*pf - a)); }
float y8(float a) { return ((-a) + (ps->f * a)); }
float y9(float a) { return ((-a) * (ps->f - a)); }
float y10(float a) { return ((-gff) / (*pf - a)); }
float y11(float a, float *q) { return ((-a) - (*q - a)); }
double y12(double a) { return ((-a) - (gdd - a)); }
float y13(float a) { return ((-a) - ((ps->f - 131.406582f) - a)); }
void y14(float a) { gff = ((-a) - (*pf - a)); }
