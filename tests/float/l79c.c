/* a byte local kept in A tested with ANDW (NOINAANDW); a variable set
   only to constants merged at one join no bar to a test value held to its
   farther target (NOBRJOINK; ext Main.c get_resetsource) */
__io volatile unsigned char IO_W;
unsigned char gx, gy;
void jn1(void) { if (IO_W & 0x80) gx = 1; }
void jn2(void) { unsigned char t = IO_W; if (t & 0x80) gx = 1; }
void jn3(void) { unsigned char t = gy; if (t & 0x80) gx = 1; }
void jn4(void) { if (gy & 0x80) gx = 1; }
unsigned int jn5(void) { unsigned char t = IO_W; return t & 0x80; }
void jn6(void) { unsigned char t = IO_W; if (t & 0x80) gx = 1; else gx = 2; }
struct { unsigned char a[8]; unsigned char r; } gpr;
void jr1(void)
{
	unsigned char rst, ret;
	rst = IO_W;
	if (rst & 0x80) ret = 1;
	else if (rst & 0x40) ret = 2;
	else if (rst & 0x20) ret = 3;
	else ret = 0;
	gpr.r = ret;
}
void jr2(void)
{
	unsigned char rst, ret;
	rst = IO_W;
	if (rst & 0x80) ret = 1;
	else ret = 0;
	gpr.r = ret;
}
void jr3(void)
{
	unsigned char rst, ret;
	rst = gy;
	if (rst & 0x80) ret = 1;
	else if (rst & 0x40) ret = 2;
	else ret = gx;
	gpr.r = ret;
}
