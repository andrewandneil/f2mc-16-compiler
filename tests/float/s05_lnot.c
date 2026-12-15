float a, b; double x, y; int i; long l;
void f1(void) { i = !a; if (i) i = 2; }
void f2(void) { i = !x; if (i) i = 2; }
void f3(void) { i = !l; if (i) i = 2; }
void f4(void) { i = a < b; if (i) i = 2; }
void f5(void) { i = x < y; if (i) i = 2; }
void f6(void) { i = !i; if (i) i = 2; }
