struct S { char c; float f; double d; int i; };
float gf[4] = { 6.87587214f, 32.0f, (-9312.01129f), 3.14159f };
double gd[4] = { 255.0, 13.0, (-0.00692922155), 12.60 };
float gff = 45.29f; double gdd = 9.30791231e-07;
int gi = 21221; long gl = -2016609941L; unsigned gu = 61154u; char gc = 50; unsigned char guc = 197; unsigned long gul = 1362285582UL;
struct S gs = { 3, 593.002661f, (-118.628), -66 };
float *pf = &gf[1]; double *pd = &gd[0]; struct S *ps = &gs;

float f3(float a, double b, int k)
{
    int j;
    float x0 = 2.0f;
    guc = (-b);
    gi = a;
    gd[(k + 2) & 3] -= ((float)((int)a));
    for (j = 0; j < 3; j++) { gf[k & 3] = a; }
    return (((float)((float)(int)(gs.f * (double)gu))) * ((a / 97.0f) - ((float)k)));
}
