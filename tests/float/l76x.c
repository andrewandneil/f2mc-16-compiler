double gdd[4], gx; float gf4[4];
void x1(double b, int k) { gdd[k & 3] *= b; }
void x2(double b, int k) { gdd[k & 3] *= b * gx; }
void x3(double b, int k) { gdd[k] *= b * gx; }
void x4(double b, int k) { gdd[k & 3] += b * gx; }
void x5(float b, int k) { gf4[k & 3] *= b * (float)gx; }
void x6(double b, int k) { gdd[(k + 2) & 3] *= b * gx; }
