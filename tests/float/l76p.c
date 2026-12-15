double *pd, gd[4], gx; unsigned long gul; int gi; float gf;
void p1(float a, double b) { *pd = b - gx; }
void p2(float a, double b) { *pd = (gi ? 2.0 : b); }
void p3(float a, double b) { *pd = b - (gi ? 2.0 : b); }
void p4(float a, double b) { *pd = (gul ? b : a) - gx; }
void p5(float a, double b) { *pd = (gul ? b : a) - (gi ? 2.0 : b); }
void p6(float a, double b) { *pd = (gul ? b : a) * (gi ? 2.0 : b); }
void p7(float a, double b) { gd[gi & 3] = (gul ? b : a) - (gi ? 2.0 : b); }
void q1(float a, double b) { *pd = (gul ? b : a) - (gi ? 2.0 : ((double)(int)(-(double)gi))); }
void q2(float a, double b) { *pd = (gul ? b : a) - (gi ? 2.0 : b); }
void q3(float a, double b) { *pd = (gul ? b : a) / (gi ? 2.0 : (double)gf); }
void q4(float a, double b) { *pd = (gul ? b : a) + (gi ? 2.0 : (double)gf); }
void q5(float a, double b) { *pd = (gul ? b : 1.0) - (gi ? 2.0 : b / a); }
void q6(float a, double b) { *pd = (gul ? b / a : 1.0) - (gi ? 2.0 : b); }
