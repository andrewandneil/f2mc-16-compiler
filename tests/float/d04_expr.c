double x, y, z, w; float a, b; int i; long l;
void f1(void) { x = x * y + z * w; }
void f2(void) { x = a + x; }
void f3(void) { a = a + x; }
void f4(void) { x = a * b; }
void f5(void) { i = x * y; }
void f6(void) { x = i * y; }
void f7(void) { x += y; }
void f8(void) { x -= 1.0; }
void f9(void) { x *= 2; }
void f10(void) { x /= y; }
void f11(void) { x++; }
void f12(void) { --x; }
void f13(void) { x = i ? y : z; }
void f14(void) { x = -(y + z); }
void f15(void) { x = y - (z - w); }
void f16(void) { a += b; a -= b; a *= 2; a /= b; }
void f17(void) { a++; --a; }
void f18(void) { y = x++; }
void f19(void) { x = (x, y); }
void f20(void) { i = !x; i = x && y; i = x || i; }
