#define TOUT (*(volatile unsigned char *)0xFFF0)
unsigned long gul = 3779789200UL;
long gl2 = 3000000000UL;
unsigned long gul2[2] = { 4000000000UL, 2147483648UL };
double gd, gd2 = 0.1f, gd3 = 144.734f;
float gf;
static void ob(unsigned char b) { TOUT = b; }
static void ow(unsigned int w) { ob((unsigned char)w); ob((unsigned char)(w >> 8)); }
static void ol(unsigned long l) { ow((unsigned int)l); ow((unsigned int)(l >> 16)); }
void f1(double b) { gd = 144.734f * b; }
void f2(void) { gd = 0.1f; }
void f3(double b) { gd = b + 0.3f; }
void f4(float a) { gd = a * 0.1f; }
void f5(void) { ol(gul); ow(1); ob(2); }
void f6(void) { *(volatile unsigned int *)0xFFF4 = 5; *(unsigned char *)0x0100 = 7; }
