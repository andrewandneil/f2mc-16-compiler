struct S { char c; float f; double d; int i; };
float gf[4] = { 58.2438f, 4772.23066f, 46.53f, 49.40f };
double gd[4] = { 189.0, 20.42, 1e10, 170.0 };
float gff = 55.0f; double gdd = 153.0;
int gi = -12528; long gl = -1554914583L; unsigned gu = 26586u; char gc = -90; unsigned char guc = 55; unsigned long gul = 2454484969UL;
struct S gs = { 3, (-3.90168242e-06f), 19.0, 40 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;

double w5(float a, double b, int k)
{
    if (k) { if ((gs.i | (k + gl))) { gdd += ((gs.f - a) * ((float)guc * (float)k)); } else { gl = a; } } else { gdd = ((double)((double)(k - gu))); }
    if (((float)k)) { ps->d = (b + a); }
    return b;
}
