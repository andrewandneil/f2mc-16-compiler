/* l78p: two operations in a product or divisor chain, one reading memory:
   that one made first */
double a, b, c, d, gd[4], *p; float fa; int gi;
double v1(void) { return a / ((b * ((p[1] - c) * (d - b))) * c); }
double v2(void) { return a / ((b * ((d - b) * (gd[1] - c))) * c); }
double v3(void) { return a / ((b * ((d - b) * (*p - c))) * c); }
double v4(void) { return a / ((b * ((p[2] - b) * (p[1] - c))) * c); }
double v5(void) { return a / ((d - b) * (c - b) * (p[1] - c)); }
double v6(void) { return a / (b * (d - b) * c * (p[1] - c)); }
double v7(void) { return a / ((d - b) * b * (p[1] - c) * c); }
double t1(void) { return a / ((d - b) * (p[1] - c)); }
double t2(void) { return a / ((d - b) * (c - b)); }
double t3(void) { return a * ((d - b) * (c - b)); }
double t4(void) { return a / ((b * ((d - b) * (c - b))) * c); }
double t5(void) { return ((d - b) * (c - b)) / a; }
double t6(void) { return a / ((b * ((d - b) * (p[1] - c))) * c); }
double t7(void) { return (a * (d - b)) * (c - b); }
double t8(void) { return a / (((d - b) * b) * (c - b)); }
double t9(void) { return a / ((d - b) * ((c - b) * b)); }
