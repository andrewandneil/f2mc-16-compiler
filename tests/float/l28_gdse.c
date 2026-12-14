double x, y; float f, g, h; long lx; int i, j;
void e1(void) { i = j + 1; f = g * h; i = 1; }
void e2(void) { i = j + 1; f = g; i = 1; }
void e3(void) { i = j + 1; lx = (long)f; i = 1; }
void e4(void) { i = j + 1; f = (float)lx; i = 1; }
void e5(void) { i = j + 1; if (x > y) j = 2; i = 1; }
void e6(void) { i = j + 1; j = (int)x; i = 1; }
void e7(void) { i = j + 1; x = 0.0; i = 1; }
void e8(void) { i = j + 1; f = 0.0f; i = 1; }
void d3(void) { i = j + 1; x = y * x; i = 1; }
void d6(void) { i = j + 1; x = y; i = 1; }
