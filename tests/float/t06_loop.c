int g, h;
void f4(void) { int i; for (i = 0; i < 3; i++) g += i; }
void f5(void) { int i; for (i = 0; i < 3; i++) { g += i; h++; } }
void f6(int k) { int i; for (i = 0; i < k; i++) g += i; }
void f7(void) { int i; for (i = 1; i <= 3; i++) g += i; }
void f8(void) { int i; i = 0; while (i < 3) { g += i; i++; } }
