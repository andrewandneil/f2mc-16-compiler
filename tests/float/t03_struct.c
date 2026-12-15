struct D { long a, b; };
struct D sx, sy, *ps;
int g;
void f1(void) { sx = sy; }
void f2(void) { sx = sy; g = 1; }
void f3(int k) { if (k) sx = sy; }
void f4(void) { sx = *ps; }
void f5(void) { int i; for (i = 0; i < 3; i++) sx = sy; }
void f6(void) { g = 2; sx = sy; }
void f7(struct D *p) { *p = sy; }
