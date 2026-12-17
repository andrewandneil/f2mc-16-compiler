/* an if or switch doing nothing: the debug lines since the last instruction dropped, or moved to the block's end (NOEMPTYHEAD); a plain block's constant local (NOLCNEST) */
int g, g2;
int v1(int a) { int e = 0; if (a) g = 1; return e; }
int v2(int a) { int e = 0; g = e; if (a) g2 = 1; return 0; }
int v3(int a) { int e = 0; return e; }
int v4(int a) { int e = 0; if (a) g = e; return 0; }
int v5(int a) { int e = 0; while (a--) g = e; return 0; }
int v6(int a) { int e; e = 0; if (a) g = 1; return e; }
int v7(int a) { int e = 0; if (a) g = 1; return 0; }
int v8(int a) { int e = 0; g = e; return 0; }
int v9(int a) { int e = 5; g = 1; return e; }
int va(int a) { int e = 5; g = 1; g2 = e; return e; }
int vb(int a) { int e = 5; if (a) g = 1; g2 = e; return e; }
int vc(int a) { int e = a; if (a) g = 1; return e; }
int w1(int a) { int e = 0; if (a) ; return e; }
int w2(int a) { int e = 0; g = e; if (a) ; return 0; }
int w3(int a) { int e = 0; if (a) ; return 0; }
int w4(int a) { int e = 0; if (a) ; g = 1; return e; }
int w5(int a) { int e = a; if (a) ; return e; }
int w6(int a) { int e = 0; int f = 3; if (a) ; return e + f; }
int w7(int a) { int e = 0; if (a) ; return g; }
int w8(int a) { int e = 0; g = 2; if (a) ; return e; }
int w9(int a) { int e = 0; switch (a) { case 1: break; } return e; }
int wa(int a) { int e = 0; switch (a) { case 1: break; } return 0; }
int wb(int a) { int e = 0; if (a) { } else { } return e; }
int wc(int a) { int e = 0; { int h = 1; g = h; } if (a) ; return e; }
int m1(int a)
{
	int e = 0;
	if (a)
		;
	return e;
}
int m2(int a)
{
	int e;
	e = 0;
	if (a)
		;
	return e;
}
int m3(int a)
{
	int e = 0;
	int f;
	if (a)
		;
	g = 1;
	return e;
}
int m4(int a)
{
	g = 1;
	{
		int e = 0;
		if (a)
			;
		g2 = e;
	}
	return 0;
}
int m5(int a)
{
	int e = 0;
	if (a)
		;
	if (a)
		;
	return e;
}
int m6(int a)
{
	int e = 0;
	if (a)
		;
	{
		int h = 2;
		g = h;
	}
	return e;
}
int g;
int n1(int a)
{
	int e = 0;
	switch (a) {
	case 1:
		break;
	}
	return e;
}
int n2(int a)
{
	int e = 0;
	switch (a) {
	case 1:
		break;
	case 2:
		break;
	default:
		break;
	}
	g = 1;
	return e;
}
int n3(int a)
{
	int e = 0;
	switch (a) {
	}
	return e;
}
int k1(int a)
{
	if (a) {
		int e = 0;
		if (g)
			;
		g2 = e;
	}
	return 0;
}
int k2(int a)
{
	if (a) {
		if (g)
			;
		g2 = 1;
	}
	return 0;
}
int k3(int a)
{
	g = 1;
	{
		if (g)
			;
		g2 = 1;
	}
	return 0;
}
int k4(int a)
{
	while (a--) {
		int e = 0;
		if (g)
			;
		g2 = e;
	}
	return 0;
}
int k5(int a)
{
	g = 1;
	{
		int e;
		if (g)
			;
		g2 = 1;
	}
	return 0;
}
