/* a do loop's body ending in a store its test alone reads: the value kept in A (NODWFWDA) */
typedef unsigned char BYTE;
BYTE bo(BYTE c);
void bs(void);
BYTE control;
void a1(void)
{
	BYTE result;
	result = 1;
	do {
		bs();
		result = bo(control);
	} while (result == 1);
	bs();
}
void a2(void)
{
	BYTE result;
	do {
		bs();
		result = bo(control);
	} while (result == 1);
	bs();
}
void a3(void)
{
	int result;
	do {
		bs();
		result = bo(control);
	} while (result == 1);
	bs();
}
void a4(void)
{
	BYTE result;
	do {
		result = bo(control);
	} while (result == 1);
}
void a5(void)
{
	BYTE result;
	do {
		bs();
		result = bo(control);
	} while (result != 0);
}
void a6(int k)
{
	BYTE result;
	do {
		if (k)
			continue;
		result = bo(control);
	} while (result == 1);
}
