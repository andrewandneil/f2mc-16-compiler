float gf, hf; double gd, hd; int g;
void f1(int k) { while (k) { k--; g++; } }
void f2(int k) { while (k) { k--; gf = hf * gf; } }
void f3(int k) { while (k) { k--; gd = hd * gd; } }
void f4(int k) { while (gf) { k--; g = k; } }
void f5(int k) { while (gd) { k--; g = k; } }
void f6(int k) { while (k) { k--; gd = hd; } }
void f7(int k, double b) { while (k ? b : gd) k--; }
void f8(int k, float b) { while (k ? b : gf) k--; }
int f9(int k) { int i, s = 0; for (i = 0; i < k; i++) s += (int)gf; return s; }
