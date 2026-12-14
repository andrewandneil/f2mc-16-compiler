int c1(float a, double b, int k) { double x0 = ((double)k); return (((int)(k ? b : 1e-3) - (int)(k ? x0 : x0)) * 4); }
int c2(double b, double x0, int k) { return ((int)(k ? b : 1e-3) - (int)(k ? x0 : x0)); }
int c3(double b, double x0, int k) { return ((int)(k ? b : 1e-3) - (int)x0); }
int c4(double b, double x0, int k) { return ((int)b - (int)(k ? x0 : b)); }
