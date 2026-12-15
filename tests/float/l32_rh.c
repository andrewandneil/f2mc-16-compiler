float fa, fb, fc, fd, gf[4]; double a, b, c, d, gd[4];
float s1(void) { return (fa * fb) * (fc * fd); }
double s2(void) { return (gd[1] * a) * (gd[2] * b); }
float s3(void) { return (gf[1] * fa) * (fb * gf[2]); }
float s4(void) { return (fa * fb) * fc; }
float s5(void) { return (gf[1] * fa) * fb; }
float s6(float x, float *q) { return (gf[1] * x) * (*q * gf[2]); }
double s7(double x, double *q) { return (gd[1] * x) * (*q * gd[2]); }
double s8(double x) { return (gd[1] * x) * gd[2]; }
double s9(double *q) { return (*q * a) * b; }
double s10(double *q) { return (a * b) * *q; }
