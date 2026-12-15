struct D { long a, b; };
struct D sx, sy;
int g, h;
void f1(int k) { int j = k * 3; sx = sy; g = j; }
void f2(void) { int i; for (i = 0; i < 3; i++) g += i; sx = sy; }
void f3(int k) { int i, j; j = k + 1; for (i = 0; i < k; i++) { sx = sy; h += j; } }
void f4(void) { int i; for (i = 0; i < 3; i++) g += i; }
