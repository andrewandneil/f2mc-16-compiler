double a, b, c, d, gd[4], *p; float fa; int gi;
double k1(void) { return (d * c) - (a * b); }
double k2(void) { return ((d * c) - a) - (a * b); }
double k3(void) { return ((d * c) - gd[1]) - (a * b); }
double k4(void) { return (gd[1] - d) - (a * b); }
double k5(void) { return (gd[1] - d) - (gd[1] + d); }
double k6(void) { return (a - d) - (b + d); }
double k7(void) { return (d * c) - (gd[1] + d); }
double k8(void) { return ((d * c) - a) - (gd[1] + d); }
double k9(void) { return ((d * c) * a) - (a * b); }
double k10(void) { return ((d * c) * a) * (a * b); }
double k11(void) { return ((d * c) + a) - (a * b); }
double k12(void) { return ((d * c) / a) - (a * b); }
double k13(void) { return (a - (d * c)) - (a * b); }
double k14(void) { return (a / (d * c)) - (a * b); }
