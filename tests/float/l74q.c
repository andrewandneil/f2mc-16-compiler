double gd[4]; long gl; char gc; double gdd;
void y1(double b, int k) { gc = ((int)(gd[(k + 1) & 3] * (double)gl) ? b : 2.5) / 90.0; }
void y2(double b, int k) { gc = ((int)(gd[k] * gdd) ? b : 2.5) / 90.0; }
void y3(double b, int k) { gdd = ((int)(gd[k] * gdd) ? b : 2.5) / 90.0; }
void y4(double b, int k) { gdd = ((gd[k] * gdd) ? b : 2.5) / 90.0; }
void y5(double b, int k) { gdd = ((int)(gd[k] * gdd) ? b : 2.5); }
void y6(double b, int k) { gdd = ((int)(gd[k]) ? b : 2.5) / 90.0; }
double gd2[4]; long gl2; unsigned gu; char gc2; double gdd; float gff, *pf;
struct S { char c; float f; double d; int i; } gs, *ps;
double w1(float a, double b, int k) {
    double x0 = (gu ? 71.0 : a);
    if ((int)a) { gdd += gdd; } else { gc2 = (((int)(gd2[(k + 1) & 3] * (double)gl2) ? x0 : 2718.79761) / ((double)90)); }
    return (double)gs.i;
}
double w2(float a, double b, int k) {
    double x0 = (gu ? 71.0 : a);
    if ((int)a) { gdd += gdd; } else { gc2 = (((int)(gd2[(k + 1) & 3] * (double)gl2) ? x0 : 2718.79761) / ((double)90)); }
    if ((2.0 >= (float)gc2)) { if ((int)(-1.5f)) { *pf = a; } else { gff -= (((float)a) * (-b)); } } else { ps->f -= ((double)a); }
    return 0;
}
