float gf[4]; int gi, gj; double gd;
void c1(double b) { if (((b >= b) * 1)) { gf[0] = 1.0f; } else { gf[1] = 2.0f; } }
void c2(double b, double c) { if (((b < c) * 1)) { gf[0] = 1.0f; } else { gf[1] = 2.0f; } }
void c3(float b, float c) { if (((b < c) * 1)) { gf[0] = 1.0f; } else { gf[1] = 2.0f; } }
void c4(double b, double c) { if (((b < c) * 2)) { gf[0] = 1.0f; } }
void c5(double b, double c) { if (-(b < c)) { gf[0] = 1.0f; } }
void c6(double b, double c) { if (((b < c) + 0)) { gf[0] = 1.0f; } }
void c7(int a, int b) { if (((a < b) * 1)) { gf[0] = 1.0f; } }
void c8(double b, double c) { if ((!(b < c)) * 1) { gf[0] = 1.0f; } }
void c9(double b, double c) { if (((b < c) * 1) && gi) { gf[0] = 1.0f; } }
void c10(double b, double c) { gi = (b < c) * 1; }
void c11(double b, double c) { while ((b < c) * 1) { b += 1.0; } gd = b; }
void c12(double b) { if ((b * 1.0)) { gf[0] = 1.0f; } }
