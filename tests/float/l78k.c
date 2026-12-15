/* l78k: chains split at a negated factor; mixed worked-out terms of a
   sum; a shared value read only in a ?: arm; a ?: copy into *pd with a
   register variable; a value shared across an unrolled loop */
struct S { char c; float f; double d; int i; };
struct S gs, *ps = &gs; double gd[4], gdd, *pd = &gd[0]; float gf[4], gff; int gi;
unsigned gu; unsigned char guc; unsigned long gul; long gl; char gc;

float k1(float a) { gff = ((a * (float)gi) * 11.2f) * (-a); return 0; }
float k2(float a, float b) { gff = ((a * b) * 11.2f) * (-a); return 0; }
double k3(double a, double b) { gdd = ((a * b) * 11.2) * (-a); return 0; }
void k4(double b, int k) { gdd = ((((-930.778) + (double)gu) + b) + ((double)guc + ((double)k / (float)gul))); }
void k5(double b, double c, double d) { gdd = (double)gu + b + (c / d) + (double)guc + (b * c) + d; }
void k6(double b, double c, double d) { gdd = (((-930.778) + (c / d)) + b) + ((double)gu + (double)guc); }

double k7(float a, double b, int k)
{
    float x2 = (k ? b : a);
    *pd = ((-(37.0 * a)) / ((float)(!a)));
    gff = x2;
    return a;
}

long k8(float a, double b, int k)
{
    double x0;
    if (k) { x0 = ((double)(b && gf[k & 3])); } else { gl = a; }
    *pd = (k ? x0 : (b * b));
    return k;
}

double k9(float a, double b, int k)
{
    int j;
    for (j = 0; j < 3; j++) { ps->d = ((-((double)b)) * ((a / a) + (-b))); }
    gs.i = k;
    return (-b);
}
