double x, y, z, w; double fd(void); int i;
void f1(void) { x = x - y * z; y = y - z * w; }
void f2(void) { int k; double t; long l; k = 1; t = x - y * z; l = 2; x = t + k + l; }
void f3(void) { char c; x = x - y * z; c = 1; i = c; }
void f4(void) { i = i && x; x = x - y * z; i = i || i; }
void f5(void) { fd(); fd(); }
void f6(void) { int a[3]; double t; x = x - y * z; t = x; a[0] = t; }
