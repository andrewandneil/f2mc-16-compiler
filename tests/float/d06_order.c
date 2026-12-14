double x, y, z, w; double fd(void); int i;
void f1(void) { x = x + y * z; }
void f2(void) { x = x - y * z; }
void f3(void) { x = x * y - z; }
void f4(void) { x = x / (y * z); }
void f5(void) { x = fd() - y; }
void f6(void) { x = y - fd(); }
void f7(void) { x = y * fd(); }
void f8(void) { x = fd() * fd(); }
void f9(void) { x = (x + y) * (z - w); }
void f10(void) { x = (x + y) / (z - w); }
void f11(void) { x = i + y; }
void f12(void) { x = y + i; }
void f13(void) { x = y - i; }
void f14(void) { x = y / (double)i; }
void f15(void) { x = -y * z; }
void f16(void) { x = y * -z; }
