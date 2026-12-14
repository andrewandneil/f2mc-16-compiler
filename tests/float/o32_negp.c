struct S { char c; float f; double d; int i; } gs, *ps; double *pd, gdd, gd[4]; long gl;
double n1(float a, double b, int k) { return ((!(a / (double)gl)) ? (23.69 + b) : (-*pd)); }
void n2(int k) { gdd = k ? 1.0 : -*pd; }
void n3(int k) { gdd = k ? 1.0 : -ps->d; }
void n4(int k) { gdd = k ? 1.0 : -gs.d; }
void n5(int k) { gdd = k ? 1.0 : -gd[k & 3]; }
void n6(void) { gdd = -*pd; }
void n7(void) { *pd = -ps->d; }
