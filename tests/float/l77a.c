struct S { float a, b; } gs[4];
struct T { long a, b; } gt[4];
void m1(void) { int i; for (i = 0; i < 4; i++) { gs[i].a = 1; gs[i].b = 2.5f + i; } }
void m2(void) { int i; for (i = 0; i < 4; i++) { gt[i].a = 1; gt[i].b = 2 + i; } }
