float gf, gh; long gl; int gi; double gd;
int w1(float a, int k) { float x1 = a; gf = x1; return k; }
int w2(long a, int k) { long x1 = a; gl = x1; return k; }
int w3(float a, int k) { float x1 = gh; gf = x1; return k; }
void w4(float a) { float x1 = a; gf = x1; }
int w5(double a, int k) { double x1 = a; gd = x1; return k; }
int w6(float a, int k) { float x1; x1 = a; gf = x1; return k; }
int w7(int a, int k) { int x1 = a; gi = x1; return k; }
float w8(float a, int k) { float x1 = a; gf = x1; return x1; }
