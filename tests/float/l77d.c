double gdd[8], gx, gy;
void h1(double b) { int i; for (i = 0; i < 8; i++) gdd[i] *= b * gx; }
void h2(double b) { int i; for (i = 0; i < 8; i++) gdd[i] = b * gx; }
void h3(double b) { int i; for (i = 0; i < 8; i++) gy += b * gx; }
void h4(double b) { int i; for (i = 0; i < 8; i++) gdd[i] += b; }
