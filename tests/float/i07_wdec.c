int i, g; double x, y;
void f1(void) { while (i--) g = 1; }
void f2(void) { double t; t = x; while (i--) y = t; }
void f3(void) { while (i--) y = x; }
void f4(void) { while (i) { y = x; i--; } }
