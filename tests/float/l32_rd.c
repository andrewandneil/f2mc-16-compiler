double a, b, c, d, e;
double m1(void) { return ((a * b) * c) * d; }
double m2(void) { return ((a * b) / c) * d; }
double m3(void) { return ((a / b) * c) * d; }
double m4(void) { return ((a * b) * c) / d; }
double m5(void) { return (a * b) * (c * d); }
double m6(void) { return (((a * b) * c) * d) * e; }
double m7(void) { return a * (b * (c * d)); }
double m8(void) { return ((a + b) + c) + d; }
double m9(void) { return ((a - b) - c) - d; }
double m10(void) { return (a * (b * c)) * d; }
