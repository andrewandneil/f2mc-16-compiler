/* l78q: label numbers of loops unrolled whole (-O 3): if and if-else in
   the copies, a statement before and after the loop, two loops */
int g, h; int ga[8]; int f(int);
void q1(void) { int i; for (i = 0; i < 3; i++) { if (ga[i]) g++; else h++; } }
void q2(void) { int i; for (i = 0; i < 4; i++) { if (ga[i]) g++; } }
void q4(int k) { int i; if (k) g = 1; for (i = 0; i < 3; i++) { if (ga[i]) g++; } }
void q5(int k) { int i; for (i = 0; i < 3; i++) { if (ga[i]) g++; } if (k) g = 1; }
void q6(void) { int i; for (i = 0; i < 3; i++) f(i); for (i = 0; i < 2; i++) f(i); }
void q7(void) { int i; for (i = 0; i < 5; i++) { if (ga[i]) g++; else h++; } }
