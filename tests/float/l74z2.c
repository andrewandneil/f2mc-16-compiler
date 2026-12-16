long fl(void); int fi(void); double fd(void); float ff(void);
float gf; double gd; long gl;
int z1(float a, int k) { float x0 = a; x0 = fl(); return k; }
int z2(float a, int k) { float x0; x0 = fi(); return k; }
int z3(float a, int k) { double x0 = fd(); return k; }
int z4(float a, int k) { float x0 = a; gf = x0; x0 = ff(); return k; }
int z5(float a, int k) { double x0 = a; x0 = fl(); return k; }
int z6(float a, int k) { float x0 = (gl ? a : 0.5f); if (k) { x0 = gd; } x0 = fl(); return k; }
int z7(float a, int k) { float x0 = fd(); return k; }
int z8(float a, int k) { float x0 = a; x0 = fl() + 1.0f; return k; }
