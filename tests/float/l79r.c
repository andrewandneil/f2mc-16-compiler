/* an element at a constant past an index, base[x + c]: the scaled
   constant taken out (NOIXPLUS, NOIXPLUSP); a leaf temporary read at a
   displacement past 127 kept low (NOLEAF1VD16); a negative byte constant
   printed signed (NOMOVXNEG) */
int tab[250]; char ct[250]; int gx; signed char gs;
void k1(int i) { tab[i + 1] = 0; }
void k2(int i) { tab[i + 100] = 0; }
void k3(int i) { ct[i + 1] = 0; }
void k4(int i) { ct[i + 100] = 0; }
int k5(int i) { return tab[i + 3]; }
void k6(int i, int *p) { p[i + 2] = 0; }
void u1(void) { unsigned char i; for (i = 0; i < 100; i++) tab[i + 100] = 0; }
void u2(void) { int i; for (i = -100; i < 100; i++) tab[i + 100] = 0; }
void u3(signed char i) { tab[i + 100] = 0; tab[i + 101] = 1; }
void u4(int i) { tab[i + 100] = 0; tab[i + 101] = 1; }
void d1(void) { unsigned char i; for (i = 0; i < 100; i++) tab[i + 100] = 0; }
void d2(void) { unsigned char i; for (i = 0; i < 100; i++) tab[i + 2] = 0; }
void d3(void) { int i; for (i = 0; i < 100; i++) tab[i + 100] = 0; }
void d4(void) { int i; for (i = 0; i < 100; i++) tab[i + 2] = 0; }
void d5(void) { unsigned char i; for (i = 0; i < 100; i++) tab[i + 30] = 0; }
void d6(void) { unsigned char i; for (i = 0; i < 100; i++) tab[i + 70] = 0; }
void m1(void) { signed char i; for (i = -100; i < 100; i++) tab[i + 100] = 0; }
void m2(void) { signed char i = -100; gx = i; }
void m3(void) { register signed char i; i = -100; while (i < 0) { tab[i + 100] = 1; i++; } }
void m4(void) { gs = 200; }
void m5(void) { signed char i = 200; gx = i; tab[i + 100] = 0; }
void m6(void) { gs = -1; }
void m7(void) { signed char i; for (i = 200; i < 100; i++) tab[i + 100] = 0; }
void j1(int i) { *(&tab[i] + 1) = 0; }
void j2(int i) { *(&tab[i] + 100) = 0; }
int j5(int i) { return *(&tab[i] + 3); }
void j6(int i, int *p) { *(&p[i] + 2) = 0; }
void j7(void) { unsigned char i; for (i = 0; i < 100; i++) *(&tab[i] + 100) = 0; }
void j8(signed char i) { *(&tab[i] + 100) = 0; *(&tab[i] + 101) = 1; }
