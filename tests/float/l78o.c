/* l78o: a common factor taken out of a sum of two products (-O 4) */
double a, b, c, d, gd[4], *p; float fa, fb, fc; int gi;
double g1(void) { return (a * c) + (d * a); }
double g2(void) { return (a * c) + (a * d); }
double g3(void) { return (c * a) + (d * a); }
double g4(void) { return (a * c) - (d * a); }
double g5(void) { return c - ((a * c) + (d * a)); }
double g6(void) { return (a * c) + (d * b); }
double g7(void) { return (a / c) + (d / c); }
double g8(void) { return (a * c) + (d * a) + b; }
double g9(void) { return (a * 2.0) + (d * a); }
double g10(void) { return (gd[1] * c) + (d * gd[1]); }
double g11(void) { return (a * c * b) + (d * a); }
double g12(void) { return b + ((a * c) + (d * a)); }
double h1(double x, double y, double z) { return (x * y) + (z * x); }
double h2(double x) { double t = x * 3.0; return (t * c) + (d * t); }
double h3(double x) { double t = a; return (t * c) + (d * t); }
float h4(void) { return (fa * fb) + (fc * fa); }
double h5(void) { return (a * c) - (a * d); }
double h6(void) { return (c * a) - (d * a) - b; }
double h7(double x) { return (a * x) + (x * c) + (d * x); }
