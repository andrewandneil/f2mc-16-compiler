/* a parameter copied into a local, put in its reads' place (NOPARAMCP); an if doing nothing passed over by the propagation (NOEMPTYIFAV) */
int g;
int c1(int a)
{
	int e = a;
	if (a)
		;
	return e;
}
int c2(int a)
{
	int e = a;
	if (a)
		g = 1;
	return e;
}
int c3(int a)
{
	int e = a;
	return e;
}
int c4(int a)
{
	int e = a;
	g = 2;
	return e;
}
int c5(int a)
{
	int e = g;
	if (a)
		;
	return e;
}
int h; char gc; int *gp;
extern void f(int);
int d1(int a) { int e = a; a = 3; return e + a; }
int d2(int a) { int e = a; g = e; h = e; return e; }
int d3(char a) { char e = a; g = 1; return e; }
int d4(int *p) { int *q = p; g = 1; return *q; }
int d5(int a) { int e = a; f(1); return e; }
int d6(int a) { int e = a; while (g) g--; return e; }
int d7(int a) { int e = a; a++; g = e; return a; }
int d8(int a, int b) { int e = a; if (b) e = b; return e; }
int d9(int a) { int e = a; *gp = 5; return e; }
int da(int a) { int e; e = a; g = 2; h = e; return 0; }
