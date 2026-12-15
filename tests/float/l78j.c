/* l78j: a ?: of two double copies with a shared tail; a value shared over
   an if on a constant; a negated copy into an element whose index is held */
struct S { char c; float f; double d; int i; };
struct S gs; double gd[4]; double gdd; char gc; unsigned gu; int gi; float gf[4];
double *pd;

int j1(float a, double b, int k)
{
    int j;
    for (j = 0; j < 2; j++) { gdd = (((unsigned)(75.0f + a)) ? gd[(k + 1) & 3] : (-((double)k / a))); }
    return 0;
}

int j2(float a, double b, int k)
{
    gdd = k ? gd[k & 3] : -b;
    return k;
}

float j3(float a, double b, int k)
{
    gi = ((double)k);
    gs.d = (((double)(164.348f * b)) * ((float)gc / (a * 820.109)));
    if (5.55) { gu = gs.d; }
    return (-((43.35f * b) - ((float)a)));
}

float j4(float a, double b)
{
    gs.d = b * (a * 3.0);
    if (1) { gu = gs.d; gi = 2; }
    return a * 3.0 + b;
}

int j5(float a, double b, int k)
{
    gd[(k + 2) & 3] += ((-b) - a);
    return 0;
}

int j6(double b, double c, int k)
{
    gd[(k + 1) & 3] *= (-b) + c;
    return 0;
}

double gx;
float j7(float a, double b)
{
    double t;
    gx = b * (t = a * 3.0);
    gi = 2;
    return t + b;
}

float j8(float a, double b)
{
    gs.d = b * a;
    gi = 2;
    gu = gs.d;
    return 0;
}
