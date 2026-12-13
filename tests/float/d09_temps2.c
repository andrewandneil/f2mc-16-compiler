double x, y, z, w; double fd(void); int i;
void f1(void) { x = (x - y * z) - (w - y * z); }
void f2(void) { x = (x - y * z) * w; }
void f3(void) { x = y * z - (x - y * z); }
void f4(void) { fd(); x = x - y * z; }
void f5(void) { x = x - y * z; fd(); }
void f6(void) { if (x - y * z > w - y * z) i = 1; }
