double gd[4]; double *pd;
double w1(float fa, double b, double c, double d, float fb, float fc) { return (((double)fa / b) / b) / ((double)(fb * fc) * 7.91); }
double w2(float fa, double b, double c, double d, float fb, float fc) { return (((double)fa / b) / c) / (double)(fb * fc); }
double w3(float fa, double b, double c, double d, float fb, float fc) { return (((double)fa / b) / c) / ((double)(fb * fc) * d); }
double w4(float fa, double b, double c, double d, float fb, float fc) { return (((double)fa / b) / b) / (c * 7.91); }
double w5(float fa, double b, double c, double d, float fb, float fc) { return (((double)fa / b) / c) / d; }
double w6(float fa, double b, double c, double d, float fb, float fc) { return (double)fa / (b * 7.91); }
double w7(float fa, double b, double c, double d, float fb, float fc) { return (((double)fa / b) / c) / gd[1]; }
double w8(float fa, double b, double c, double d, float fb, float fc) { return (((double)fa / b) / c) / (double)fb; }
double w9(float fa, double b, double c, double d, float fb, float fc) { return ((pd[0] / b) / c) / (double)fb; }
double wa(float fa, double b, double c, double d, float fb, float fc) { return ((gd[2] / b) / c) / gd[1]; }
double wb(float fa, double b, double c, double d, float fb, float fc) { return ((gd[2] / b) / 7.91) / gd[1]; }
double wc(float fa, double b, double c, double d, float fb, float fc) { return ((gd[2] / b) / c) / 7.91; }
double wd(float fa, double b, double c, double d, float fb, float fc) { return ((d / b) / c) / (double)(fb * fc); }
double we(float fa, double b, double c, double d, float fb, float fc) { return ((d / b) / c) / (double)fb; }
double wf(float fa, double b, double c, double d, float fb, float fc) { return (((double)fa / b) / c) / (fb * fc); }
