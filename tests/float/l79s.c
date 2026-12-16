/* a byte local set to a constant and stored widened: the word's constant
   (NOLCWIDE); a negative constant into a register byte printed signed,
   into memory unsigned (NOMOVXNEG) */
int gx; unsigned char gb;
void e1(void) { gx = 200; }
void e2(void) { gx = 5; }
void e3(void) { gx = -100; }
void e4(void) { gx = (unsigned char)200; }
void e5(void) { gx = (signed char)-100; }
void e6(void) { gb = (signed char)-100; }
void e7(void) { gb = 156; }
void e8(void) { gx = -5; }
void e9(void) { signed char i = -5; gx = i; }
long gl;
void c1(void) { int i = -100; gx = i; }
void c2(void) { signed char i = -100; gx = i; }
void c3(void) { unsigned char i = 200; gx = i; }
void c4(void) { signed char i = 5; gx = i; }
void c5(void) { signed char i = -100; gb = i; }
void c6(void) { signed char i = -100; gl = i; }
struct s7 { int a; signed char n; };
void f1(struct s7 *p) { p->n = 0xFF; }
void f2(struct s7 *p) { p->n = -1; }
void f3(struct s7 *p) { p->n = -100; }
signed char g7; void f4(void) { g7 = 0xFF; } void f5(void) { g7 = -1; }
void f6(void) { signed char i; for (i = -100; i < 100; i++) g7 = i; }
