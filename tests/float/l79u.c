/* a word call's value into a byte register variable: extended (NORVCALLX, wrong code before); a register word's test load kept for the body (NOKEEPABR) */
int gs(int a);
int g;
void a1(int a)
{
	while (a) {
		if (a == 3) {
			gs(1);
		}
		a = gs(a);
	}
}
void a2(int a)
{
	while (a) {
		if (a == 3) {
			while (1) ;
		}
		a = gs(a);
	}
}
void a3(int a)
{
	while (a) {
		if (a == 3) {
			for (;;) gs(2);
		}
		a = gs(a);
	}
}
void a4(int a)
{
	while (a) {
		if (a == 3)
			return;
		a = gs(a);
	}
}

void b1(int a)
{
	while (a) {
		gs(a);
		a = gs(a);
	}
}
void b2(int a)
{
	while (a) {
		g = a;
		a = gs(a);
	}
}
void b3(int a)
{
	while (a) {
		if (a & 1)
			gs(1);
		a = gs(a);
	}
}
void b4(int a, int b)
{
	while (a) {
		b = a + b;
		a = gs(b);
	}
}
void b5(char a)
{
	while (a) {
		if (a == 3)
			gs(1);
		a = gs(a);
	}
}
void b6(int a)
{
	int i;
	for (i = 0; a; i++) {
		if (a == i)
			gs(1);
		a = gs(a);
	}
}
void b7(int a)
{
	while (!a) {
		if (a == 3)
			gs(1);
		a = gs(a);
	}
}
void b8(unsigned a)
{
	while (a) {
		if (a > 3)
			gs(1);
		a = gs(a);
	}
}
void c1(char a)
{
	a = gs(a);
	g = a;
}
void c2(char a)
{
	while (a) {
		a = gs(a);
	}
}
void c3(char a)
{
	while (a) {
		gs(1);
		a = gs(a);
	}
}
void c4(char a)
{
	do {
		a = gs(a);
	} while (a);
}
void c5(unsigned char a)
{
	while (a) {
		if (a == 3)
			gs(1);
		a = gs(a);
	}
}
void c6(signed char a)
{
	while (a) {
		if (a == 3)
			gs(1);
		a = gs(a);
	}
}
int h;
void d1(char a)
{
	a = h + 1;
	g = a;
}
void d2(char a)
{
	a = h;
	g = a;
}
void d3(char a)
{
	a = gs(1);
	gs(a);
}
void d4(char a, int b)
{
	a = b * 3;
	g = a;
}
void d5(void)
{
	char a;
	a = gs(1);
	g = a;
	gs(a);
}
void d6(char a)
{
	a = (char)gs(1);
	g = a;
}
