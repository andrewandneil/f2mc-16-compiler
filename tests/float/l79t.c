/* endless loops late: no line after the jump back (NOINFNOLN); an empty statement's line dropped between an if's test and the loop (NOINFEMPTY) */
unsigned char soch;
unsigned char gs(int a);
void q1(void)
{
	soch = gs(3);

	if (soch == -1) {
		{};
		while (1) ;
	}

	gs(5);
}
void q2(void)
{
	soch = gs(3);
	if (soch == 2) {
		while (1) ;
	}
	gs(5);
}
void q3(void)
{
	soch = gs(3);
	if (soch == 2) {
		{};
		for (;;) {}
	}
	gs(5);
}
void r1(void)
{
	gs(1);
	while (1) ;
}
void r2(int a)
{
	if (a) {
		while (1) ;
	}
	gs(5);
}
void r3(int a)
{
	if (a) {
		while (1) ;
	} else {
		gs(4);
	}
	gs(5);
}
void r4(int a)
{
	if (a)
		for (;;) ;
	gs(5);
}
void r5(int a)
{
	while (a) {
		if (a == 3) {
			while (1) ;
		}
		a = gs(a);
	}
}
void r6(int a)
{
	if (a) {
		gs(2);
		while (1) ;
	}
	gs(5);
}
void e1(int a)
{
	if (a) {
		;
		while (1) ;
	}
	gs(5);
}
void e2(int a)
{
	if (a) {
		;
		gs(1);
	}
	gs(5);
}
void e3(int a)
{
	gs(2);
	;
	while (1) ;
}
void e4(int a)
{
	if (a) {
		gs(3);
		;
		while (1) ;
	}
	gs(5);
}
void e5(int a)
{
	if (a) {
		{}
		while (1) ;
	}
	gs(5);
}
void e6(int a)
{
	if (a) {
		;
		for (;;) gs(1);
	}
	gs(5);
}
