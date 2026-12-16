double gd, gh; float gf; int gi;
int x1(double a, int k) { double y = a; double z = -a; gd = y; return k; }
double x2(double a, int k) { double y = a; gd = y; return y; }
float x3(float a, int k) { float y = a; gf = y; return y + 1.0f; }
int x4(float a, int k) { float y = a; int z = k + 1; gf = y; return z; }
float x5(float a, int k) { float y = a; gi = k; return y; }
int x6(float a, int k) { float y = a; float z = y; gf = z; return k; }
float x7(float a, int k) { float y = a; if (k) gf = y; return k; }
struct S { char c; float f; double d; int i; } gs;

int v1(float a, double b, int k) { double x0 = (-a); float x1 = a; double x2 = (-b); gs.f = x1; x0 = ((-b) / a); return k; }
int v2(float a, double b, int k) { float x1 = a; gs.f = x1; return k; }
int v3(float a, double b, int k) { float x1 = a; double x2 = (-b); gs.f = x1; return k; }
int v4(float a, double b, int k) { float x1 = a; gs.f = x1; x1 = b / a; return k; }
int v5(float a, double b, int k) { double x0; float x1 = a; gs.f = x1; x0 = ((-b) / a); return k; }
int v6(float a, double b, int k) { float x1 = a; gf = x1; b = b / a; return k; }
