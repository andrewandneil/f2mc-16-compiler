double *pd, gd[4];
double t1(float a, double b, int k) { return (-(k ? (a * *pd) : (double)k)); }
double t2(float a, double b, int k) { return (-(k ? b : (double)k)); }
void t3(float a, double b, int k) { gd[(k + 2) & 3] /= ((a - a) * ((double)k * b)); }
void t4(float a, double b, int k) { gd[1] /= ((a - a) * b); }
void t5(float a, double b, int k) { gd[1] = ((a - a) * ((double)k * b)); }
