double a, b, c, d, gd[4], *p; float fa; int gi;
double g(double, double);
double h1(void) { return (gd[1] - (d * c)) - (gd[1] + d); }
double h2(void) { return (gd[1] - (d * c)) * (gd[1] + d); }
double h3(void) { return (gd[1] / (d * c)) - (a * b); }
void h4(void) { a = gd[1] - (d * c); }
double h5(void) { return (gd[1] - (d * c)) - ((gd[1] - (a * b)) - d); }
double h6(void) { return ((gd[1] - (d * c)) - a) - (gd[1] + d); }
double h7(void) { return (a - (d * c)) - (gd[1] + d); }
double h8(void) { return g(gd[1] - (d * c), gd[1] + d); }
double h9(void) { return (p[1] - (d * c)) - (p[2] + d); }
double h10(void) { return ((d * c) - gd[1]) - (gd[1] + d); }
double h11(void) { return (gd[1] - (d * c)) - (gd[1] - (a * b)); }
double h12(void) { return -(gd[1] - (d * c)) - (gd[1] + d); }
