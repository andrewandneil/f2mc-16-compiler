double gdd; struct S { char c; float f; double d; int i; } gs;
double r1(float a, double b, int k) { return b; }
double r2(float a, double b, int k) { return -b; }
double r3(float a, double b, int k) { return -gdd; }
double r4(float a, double b, int k) { return gdd; }
double r5(double b) { return -b; }
double r6(double b) { return b; }
double r7(int k, double b) { return -b; }
double r8(float a, double b, int k) { gdd = gdd + b; return -b; }
