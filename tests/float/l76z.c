float gf4[4], gf; double gx; int gi;
struct S { float a, b; } gs[4];
void z1(float b, int k) { gf4[k & 3] -= b; }
void z2(int k) { gf4[k & 3] += gf; }
void z3(int k) { gf4[k & 3] *= 2.0f; }
float z4(float b, int k) { return gf4[k & 3] *= b; }
void z5(float b, int k) { gf4[k & 3] -= gf * b; }
void z6(float b, int k) { gs[k & 3].b *= b; }
void z7(int k) { gf4[k & 3] += (float)gi; }
