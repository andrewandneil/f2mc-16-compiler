/* a long local set once to a constant: the constant in its place (NOLCLONG, NOLCLSWAP, NOLCLFOLD); not kept past an if (NOCROSSKL) */
unsigned long s1(unsigned long a)
{
	unsigned long e = 0UL;
	switch (a) {
	case 0xFFUL:
		break;
	case 0UL:
		break;
	default:
		break;
	}
	return e;
}
unsigned int s2(unsigned int a)
{
	unsigned int e = 0;
	switch (a) {
	case 0xFF:
		break;
	case 0:
		break;
	default:
		break;
	}
	return e;
}
unsigned long s3(unsigned long a)
{
	unsigned long e = 0UL;
	if (a)
		;
	return e;
}
unsigned long s4(unsigned long a)
{
	unsigned long e = 0UL;
	return e;
}
unsigned long s5(unsigned int a)
{
	unsigned long e = 0UL;
	switch (a) {
	case 3:
		break;
	}
	return e;
}
unsigned int t1(unsigned int a)
{
	unsigned int e = 0;
	if (a)
		;
	return e;
}
unsigned long t2(unsigned long a)
{
	unsigned long e = 0UL;
	if (a)
		;
	return e;
}
unsigned long t3(unsigned int a)
{
	unsigned long e = 5;
	if (a)
		a = 3;
	return e + a;
}
unsigned char t4(unsigned char a)
{
	unsigned char e = 0;
	if (a)
		;
	return e;
}
long t5(int a)
{
	long e = 7;
	if (a)
		;
	return e;
}
unsigned long g1(unsigned int a) { return 5UL + a; }
unsigned long g2(unsigned int a) { return a + 5UL; }
unsigned long g3(unsigned long a) { return 5UL + a; }
unsigned long g4(unsigned int a) { unsigned long e = 5; return e + a; }
long gl; unsigned long gu; int gi;
void h1(void) { long e = -5; gl = e; }
void h2(void) { unsigned long e = 0x12345UL; gu = e; gl = e + 1; }
int h3(long a) { long e = 100000L; return a < e; }
void h4(int a) { long e = 3; gl = e << a; }
void h5(void) { long e = -1; gi = (int)e; }
void h6(unsigned long a) { unsigned long e = 0x10000UL; gu = a * e; }
void h7(void) { long e = 7; while (gi) { gl = e; gi--; } }
long h8(long a) { long e = 2; return e - a; }
void h9(unsigned long a) { unsigned long e = 0xFF00UL; gu = e & a; gl = e | a; }
