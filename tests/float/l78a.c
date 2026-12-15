int g, h; int ga[8];
void a3(void) { int i; for (i = 0; i < 3; i++) g += i; }
void a4(void) { int i; for (i = 0; i < 4; i++) g += i; }
void a5(void) { int i; for (i = 0; i < 5; i++) g += i; }
void a6(void) { int i; for (i = 0; i < 6; i++) g += i; }
void b3(void) { int i; for (i = 0; i < 3; i++) g += h; }
void c3(void) { int i; for (i = 0; i < 3; i++) ga[i] = g; }
void d3(void) { int i; for (i = 1; i < 4; i++) g ^= i; }
void e3(void) { int i; for (i = 0; i < 3; i++) { g += i; h -= i; } }
