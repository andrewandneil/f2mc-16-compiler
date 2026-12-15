float g, h, *pg, arr[5]; int i; long l; unsigned char uc;
struct S { char c; float f; } s, *ps;
float f1(float a, float b) { float t; t = a * b; return t + a; }
float f2(float a) { return -a; }
float f3(float a) { return a > 0 ? a : -a; }
void f4(void) { *pg = g + h; pg[2] = *pg * 2; }
void f5(void) { arr[i] = arr[i+1] - g; }
void f6(void) { ps->f += g; s.f -= 1.5f; }
void f7(void) { g = (g + h) * (g - h); }
void f8(void) { g = f1(g, h) + f2(h); }
void f9(void) { if (g > h && h != 0) i = 1; else if (g <= 1.0f) i = 2; }
void f10(void) { i = g; l = h * 3; uc = g; }
void f11(void) { g = i * h + l; }
void f12(void) { float t = g; g = h; h = t; }
void f13(void) { while (g < 100.0f) g = g * 1.5f; }
void f14(void) { g++; h--; ++*pg; }
void f15(void) { g = -(g + h); h = -f2(g); }
void f16(void) { g = i ? g : h; }
