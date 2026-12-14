float a, b; double x, y; int r;
void f1(void) { if (a < b) r = 1; }
void f2(void) { if (a == b) r = 1; }
void f3(void) { if (a) r = 1; }
void f4(void) { if (!a) r = 1; }
void f5(void) { r = a > b; }
void f6(void) { if (a && b) r = 1; }
void f7(void) { if (x < y) r = 1; }
void f8(void) { if (x != y) r = 1; }
void f9(void) { if (x) r = 1; }
void f10(void) { if (!x) r = 1; }
void f11(void) { r = x >= y; }
void f12(void) { if (a > 1.5f) r = 1; }
void f13(void) { if (x > 1.5) r = 1; }
void f14(void) { if (a > 0) r = 1; }
