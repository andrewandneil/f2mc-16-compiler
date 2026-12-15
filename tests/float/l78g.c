double gd, ge; double ga[4]; void h(void); struct T { double d; } gt;
double e1(double a, double b) { gd = b * b; return a / (b * b); }
double e2(double a, double b) { double x; x = b * b; gd = x; return a / (b * b); }
double e3(double a, double b) { gd = b * b; h(); return a / (b * b); }
double e4(double a, double b) { gd = b * b; ge = a; return a / (b * b); }
double e5(double a, double b) { ga[1] = b * b; return a / (b * b); }
double e6(double a, double b) { gt.d = b * b; return a / (b * b); }
double e7(double a, double b) { gd = -b; return -b; }
double e8(double a, double b) { gd = b * b; ga[0] = b * b; return a / (b * b); }
double e9(double a, double b) { gd = b * b; gd = gd + 1.0; return a / (b * b); }
double ea(double a, double b) { gd = b * b; return a / (b * b) / a; }
