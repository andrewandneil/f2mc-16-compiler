/* a value's ?: with a constant local's test: the live arm (NOLCWCOND), the debug lines before it as before an empty if (NOEHCOND) */
int g;
int fe(void)
{
	int e = 5;
	return e > 3 ? e + 1 : 0;
}
int ff(int a)
{
	int e = 5;
	g = a;
	return e > 3 ? e + 1 : 0;
}
void fg(int a)
{
	int e = 5;
	g = e > 3 ? a : 0;
}
