int g, h; int ga[8]; char gc[8]; long gl; int f(int);
void v01(void) { int i; for (i = 0; i < 3; i++) f(i); }
void v02(void) { int i; for (i = 0; i < 3; i++) { if (ga[i]) g++; else h++; } }
void v03(void) { int i, j; for (i = 0; i < 2; i++) for (j = 0; j < 2; j++) ga[i * 2 + j] = g; }
int v04(void) { int i; for (i = 0; i < 3; i++) g += i; return i; }
void v05(void) { int i; for (i = 0; i < 3; i++) { ga[i] = g; gc[i] = h; ga[i + 3] = h + g; gl += i; } }
void v06(void) { int i; for (i = 0; i <= 2; i++) g += ga[i]; }
void v07(void) { int i; for (i = 3; i > 0; i--) g += ga[i]; }
void v08(void) { char i; for (i = 0; i < 3; i++) g += ga[i]; }
void v09(void) { unsigned i; for (i = 0; i < 3; i++) g += ga[i]; }
void v10(void) { long i; for (i = 0; i < 3; i++) g += ga[i]; }
void v11(void) { int i; for (i = 0; i < 3; i++) { if (ga[i]) break; g++; } }
void v12(void) { int i; for (i = 0; i < 3; i++) { if (ga[i]) continue; g++; } }
void v13(void) { int i; for (i = 0; i < 2; i++) g += ga[i]; }
void v14(void) { int i; for (i = 0; i < 5; i++) g += ga[i]; }
void v15(void) { int i; for (i = 0; i < 3; i += 1) g += ga[i]; }
void v16(void) { int i; for (i = 0; i < 6; i += 2) g += ga[i]; }
void v17(int k) { int i; for (i = 0; i < 3; i++) ga[i] = k; }
void v18(void) { int i; i = 0; while (i < 3) { g += ga[i]; i++; } }
void v19(void) { int i; for (i = 0; i < 3; ++i) g += ga[i]; }
void v20(void) { int i; for (i = 0; i < 1; i++) g += ga[i]; }
void v21(void) { int i; for (i = 0; i < 4; i++) { ga[i] = g; ga[i + 4] = h; } }
void v22(void) { int i; for (i = 0; i < 3; i++) { int t = ga[i]; g += t * t; } }
