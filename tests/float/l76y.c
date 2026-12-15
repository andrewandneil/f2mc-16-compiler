float gf4[4], gf; double gx; int gi;
void y1(float b, int k) { gf4[k & 3] *= b; }
void y2(float b, int k) { gf4[k & 3] += b * gf; }
void y3(float b, int k) { gf4[k] -= b * (float)gx; }
void y4(float b, int k) { gf4[k & 3] /= (float)gx; }
void y5(float b, int k) { gf4[(k + 1) & 3] *= b * (float)gx; }
