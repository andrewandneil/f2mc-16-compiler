double gd; int gi;
float c1(float a, double b, int k) { float x1; x1 = b - (double)(k ? a : 1e-10); return x1; }
float c2(float a, double b, int k) { float x1; x1 = b - (double)(k ? a : 1e-10); gi = k; return x1 + a; }
double c3(float a, double b, int k) { double x1; x1 = b - (double)(k ? a : 1e-10); return x1; }
float c4(float a, double b, int k) { float x1; x1 = b + (double)(k ? a : 1e-10); return x1; }
float c5(float a, double b, int k) { float x1 = 2.0f; x1 = b - (double)(k ? a : 1e-10); return x1; }
long c6(float a, double b, int k) { long x1; x1 = (k ? b : 1e-10); return x1; }
float c7(float a, double b, int k) { float x1; x1 = b * (double)(k ? a : 1e-10); return x1; }
float c8(float a, double b, int k) { float x1; x1 = (double)(k ? a : 1e-10) - b; return x1; }
