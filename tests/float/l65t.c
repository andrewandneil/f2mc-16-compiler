double a, b, c, d, gd[4], *p; float fa;
double t1(void) { return a * b; }
double t2(void) { return c - (a * b); }
double t3(void) { return c - ((a * b) + d); }
double t4(void) { return c - ((gd[1] + a) + (a * b)); }
double t5(void) { return c - (gd[1] + (a * b)); }
double t6(void) { return c - ((double)fa + (a * b)); }
double t7(void) { return c - (((double)fa + a) + (b * a)); }
double t8(void) { return c - (((double)fa + a) + (a + b) * (c * d)); }
