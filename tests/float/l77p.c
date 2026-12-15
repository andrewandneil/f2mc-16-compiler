struct S { char c; float f; double d; int i; };
float gf[4] = { 162.0f, 8.99658384e-05f, 1.0f, 45.56f };
double gd[4] = { 41.27, (-257.781), 23.0, 20.72 };
float gff = 194.0f; double gdd = 171.0;
int gi = 3527; long gl = 1888596387L; unsigned gu = 57521u; char gc = 91; unsigned char guc = 8; unsigned long gul = 1187521607UL;
struct S gs = { 3, 40.0f, 47.58, -34 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;
double f1(float a, double b, int k);
float f2(float a, double b, int k)
{
    int j;
    float x0 = (-b);
    float x1 = 1.91f;
    gd[(k + 2) & 3] *= ((double)k);
    for (j = 0; j < 2; j++) { gu = ((-(float)gc) * ((float)gdd)); }
    gs.d = (((gs.f * b) * (ps->d - 39.5)) * 2.0);
    *pd = f1(ps->f, gs.d, gi);
    return (((b * a) - ((double)29.61)) * (((float)gd[(k + 1) & 3]) * (k ? b : a)));
}
