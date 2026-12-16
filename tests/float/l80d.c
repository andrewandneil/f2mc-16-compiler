/* a word local set once to a constant: arithmetic with another constant folded, a comparison where it is a value (NOLCWFOLD, NOLCWCMP); a test left */
int g; unsigned int u; char c;
void f1(void) { int e = 5; g = e + 1; }
void f2(void) { int e = 5; g = e * 2; }
void f3(void) { int e = 5; g = e - 7; }
void f4(void) { int e = 5; g = (e & 3) | 8; }
void f5(void) { char e = 5; c = e + 1; }
void f6(int a) { int e = 5; g = e + a; }
void f7(void) { int e = 5; int f = 6; g = e + f; }
int f8(void) { int e = 5; return e == 5; }
void f9(void) { unsigned int e = 0xFFFF; u = e + 1; }
void fa(void) { int e = 5; g = 1 + e + 2; }
void fb(void) { int e = 5; if (e & 4) g = 1; }
void fc(void) { int e = 5; if (e == 5) g = 1; }
void fd(int a) { int e = 5; if (a) g = e + 1; else g = (e == 4); }
int fe(void) { int e = 5; return e > 3 ? e + 1 : 0; }
