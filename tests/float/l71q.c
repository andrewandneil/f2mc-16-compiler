double gd[4];
double q1(double b, int k) { double x0 = b * 3.0; if (k) x0 = b; return b; }
void q2(double b, int k) { double x0 = b * 3.0; if (k) x0 = b; }
int q3(double b, int k) { double x0 = b * 3.0; if (k) x0 = b; return k; }
void q4(double b, int k) { double x0 = b * 3.0; if (k) x0 = b; gd[0] = b; }
void q5(double b, int k) { double x0 = b * 3.0; x0 = b; }
void q6(double b, int k) { double x0; if (k) x0 = b; }
void q7(double b, int k) { double x0; x0 = b * 3.0; if (k) x0 = b; }
void q8(double b, int k) { double x0 = b * 3.0; if (k) gd[1] = b; }
void q9(double b, int k) { double x0 = b * 3.0; }
void q10(double b, int k) { double x0 = b; if (k) x0 = b; }
