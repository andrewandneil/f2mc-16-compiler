/* a parameter first met as a plain store not reading it: not loaded on entry (NOPDEAD) */
int gs(int a);
int g, h;
void p1(int a)
{
	a = gs(1);
	gs(a);
}
void p2(char a)
{
	a = gs(1);
	gs(a);
}
void p3(char a)
{
	a = h;
	g = a;
}
void p4(int a)
{
	a = h;
	g = a;
	gs(a);
}
void p5(char a, int b)
{
	a = gs(b);
	gs(a);
}
void p6(char a)
{
	gs(2);
	a = gs(1);
	gs(a);
}
void p7(long a)
{
	a = gs(1);
	gs(a);
}
void p8(char a)
{
	a = gs(1);
	g = a;
	gs(a);
	gs(a);
}
void s1(int a)
{
	if (h)
		a = gs(1);
	gs(a);
}
void s2(int a)
{
	a += gs(1);
	gs(a);
}
void s3(int a)
{
	gs(2);
	a = gs(1);
	gs(a);
	gs(a);
}
void s4(int a, int b)
{
	b = gs(a);
	gs(b);
	gs(a);
}
void s5(int a)
{
	a = gs(a);
	gs(a);
}
void s6(int a)
{
	int i;
	for (i = 0; i < 3; i++)
		gs(i);
	a = gs(1);
	gs(a);
}
void s7(int a)
{
	a = 5;
	while (a) a = gs(a);
}
void s8(int *a)
{
	a = &g;
	*a = 3;
	gs(*a);
}
