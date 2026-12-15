double *pd; long f0(float a, double b, int k); double gd;
void g1(float a, double b) { *pd = f0((-129.052f), a, (int)(b - a)); }
void g2(float a, double b) { *pd = f0(1.0f, a, 3); }
void g3(float a, double b) { gd = f0(1.0f, a, 3); }
void g4(float a, double b) { *pd = f0(1.0f, b, 3); }
