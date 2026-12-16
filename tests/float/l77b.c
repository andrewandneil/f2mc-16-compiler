float gf4[4]; double gdd[4]; int gi;
void v1(double b) { int i; for (i = 0; i < 4; i++) gdd[i & 3] *= b; }
void v2(float b) { int i, j; for (i = 0, j = 3; i < 4; i++, j--) { gf4[i] *= b; gi += j; } }
void v3(float b) { int i, j, k; for (i = 0, j = 3, k = 1; i < 4; i++, j--, k += 2) { gf4[i & 3] += b; gi += j + k; } }
void v4(double b) { int i, j; for (i = 0, j = 3; i < 4; i++, j--) { gdd[i] -= b; gi += j; } }
