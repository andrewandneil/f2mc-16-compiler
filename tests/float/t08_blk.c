struct D { long a, b; };
struct D sx, sy;
int g, h;
void h1(int k) { int j = k * 3; sx = sy; g = j; h = j; }
void h2(int k) { int j = k * 3; sx = sy; g = j; h = j; g += j; }
void h3(int k) { int j = k * 3; if (k > 2) g = 1; sx = sy; g = j; }
void h4(int k) { int j = k * 3; if (k > 2) sx = sy; else g = 1; g = j; }
void h5(int k) { int j = k * 3; sx = sy; if (k) g = j; }
void h6(int k) { int j = k * 3, m = k + 5, n = k - 1; sx = sy; g = j; h = m; g = n; }
void h7(int k) { int j = k * 3; sx = sy; g = j; h = k; }
void h8(int k) { int j; j = k * 3; g = 4; sx = sy; g = j; }
