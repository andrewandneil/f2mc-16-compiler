double d, c, b, a;
double k1(void) { return (a * b) * c; }
double k2(void) { return (c * b) * a; }
double k3(void) { return a * (b * c); }
double k4(void) { return c * (b * a); }
double k5(double p, double q) { return (p * q) * a; }
double k6(double p, double q) { return (q * p) * a; }
double k7(double p, double q) { return (a * p) * q; }
double k8(double p, double q) { return (p * a) * q; }
double k9(double p) { double l = a + 1.0; double m = b + 2.0; return (l * m) * p; }
double k10(double p) { double l = a + 1.0; double m = b + 2.0; return (m * l) * p; }
double k11(double p) { double l = a + 1.0; double m = b + 2.0; return (p * l) * m; }
double k12(double p) { double l = a + 1.0; double m = b + 2.0; return (p * m) * l; }
double k13(double p, double q) { return (q * a) * p; }
double k14(double p, double q) { return (a * q) * p; }
