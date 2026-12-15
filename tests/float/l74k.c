double gd[4]; float gf; int gi; long gl;
int k1(double b) { double x0 = 24.65; return (int)x0; }
int k2(double b) { double x0 = 24.65; return (int)((double)x0); }
void k3(double b) { double x0 = 24.65; gd[0] = x0 * 2.0; }
void k4(double b) { double x0 = 24.65; gf = x0; }
void k5(double b) { double x0 = 24.65; gd[0] = x0 + 1.0 + b; }
void k6(double b) { double x0 = 24.65; gd[0] = -x0; }
void k7(double b) { float x0 = 2.5f; gd[0] = x0; }
void k8(double b, int k) { double x0 = 24.65; if (k) gi = (int)x0; }
void k9(double b) { double x0 = 24.65; gl = x0; }
void k10(double b) { double x0 = 24.65; gi = x0 > 3.0; }
