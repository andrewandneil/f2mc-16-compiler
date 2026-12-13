struct D { long a, b; };
struct D sx, sy;
int g, h;
void g1(int k) { int j = k * 3; sx = sy; g = j; }
void g2(int k) { int j = k * 3; sx = sy; g = j; h = j; g += j; h += j; }
void g3(int k) { int j = k * 3; g = j; sx = sy; }
void g4(int k) { int j = k * 3; sx = sy; g = j; sy = sx; h = j; }
void g5(int k) { int j = k * 3; if (k) sx = sy; g = j; }
void g6(int k) { int j = k * 3, m = k + 5; sx = sy; g = j; h = m; }
void g7(int k) { int j = k * 3; while (g) { sx = sy; g -= j; } }
void g8(void) { int i; for (i = 0; i < g; i++) sx = sy; }
