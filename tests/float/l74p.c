float ff(void); float gf, gh; double gd; double fd(void);
int p1(float a, int k) { float x0 = a; gf = x0; x0 = ff(); return k; }
int p2(float a, int k) { float x0 = a; gf = x0; x0 = ff(); gh = x0; return k; }
int p3(double a, int k) { double x0 = a; gd = x0; x0 = fd(); gd = x0; return k; }
int p4(float a, int k) { float x0 = a; gf = x0; x0 = gh * 2.0f; gh = x0; return k; }
int p5(float a, int k) { float x0 = a; gf = x0; if (k) x0 = ff(); gh = x0; return k; }
