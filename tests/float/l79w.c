/* a written parameter read once besides its one store: left in its slot (NOPW1R); -O 4 an empty while with an invariant test unguarded (NOEMPTYINV) */
int gs(int a);
int h;
void w1(int a)
{
	if (h)
		a = gs(1);
	gs(a);
}
void w2(int a)
{
	if (h)
		a = gs(1);
	gs(a);
	gs(a);
}
void w3(int a)
{
	if (h)
		a = 4;
	gs(a);
}
void w4(int a)
{
	if (a)
		a = gs(1);
	gs(a);
}
void w5(int a)
{
	if (h)
		a = gs(1);
	else
		a = gs(2);
	gs(a);
}
void w6(int a)
{
	gs(a);
	if (h)
		a = gs(1);
	gs(a);
}
void w7(int a)
{
	if (h)
		a = gs(1);
	h = a;
}
volatile int vh;
struct b { unsigned char b0:1, b1:1, b2:1, b3:1; } bs;
volatile struct b vbs;
void k1(void) { while (h == 3) ; gs(2); }
void k2(void) { while (vh == 3) ; gs(2); }
void k3(void) { while (bs.b3 == 0) ; gs(2); }
void k4(void) { while (vbs.b3 == 0) ; gs(2); }
void k5(void) { while (h & 8) ; gs(2); }
void k6(void) { while (vh) ; gs(2); }
void k7(void) { while (h) ; gs(2); }
void k8(void) { while (h < 5) ; gs(2); }
void m1(int a)
{
	while (a == 3) ;
	gs(a);
}
void m2(void)
{
	gs(1);
	while (h == 3) ;
	gs(2);
}
void m3(int a)
{
	while (a) {
		gs(1);
		while (h == 3) ;
		a = gs(a);
	}
}
void m4(int a)
{
	while (a) {
		while (h) ;
		a = gs(a);
	}
}
void n1(int a)
{
	while (a) {
		if (a == 3) {
			while (1) ;
		}
		a = gs(a);
	}
}
void n2(int a)
{
	while (a) {
		if (a == 3)
			gs(1);
		a = gs(a);
	}
}
void n3(int a)
{
	while (a) {
		if (a == 3)
			for (;;) gs(2);
		a = gs(a);
	}
}
void n4(int a)
{
	while (a) {
		if (a == 3)
			return;
		a = gs(a);
	}
}
void n5(int a)
{
	while (a) {
		while (a == 3) ;
		a = gs(a);
	}
}
