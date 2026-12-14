float gf; long gl; int gi;
int f1(float b, int k) { return (int)(k ? b : 1.0f); }
float f2(float b, float x, int k) { return (k ? b : 1.0f) + x; }
void f3(float b, int k) { gi = (int)(k ? b : 1.0f); }
long f4(long b, int k, long j) { return (k ? b : 1L) * j; }
long f5(long b, int k, long j) { return (k ? b : 1L) / j; }
void f6(float b, int k) { gl = (long)(k ? b : 2.0f); }
double f7(float b, int k) { return (double)(k ? b : 2.0f); }
int f8(float b, float c, int k) { return (int)(k ? b : c); }
