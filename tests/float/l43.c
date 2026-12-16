double a,b,c,d,e,f,g,h;
double u1(void) { return (a * b) * c; }
double u2(void) { return (c * b) * a; }
double u3(void) { return (b * c) * a; }
double u4(void) { return ((a * b) * c) * d; }
double u5(void) { return ((d * c) * b) * a; }
double u6(void) { return ((b * d) * a) * c; }
double u7(void) { return a * (b * c); }
double u8(void) { return c * (b * a); }
double u9(void) { return (e * f) * g; }
double u10(void) { return (a * b) * (c * d); }
double u11(void) { return (d * c) * (b * a); }
