/* l78r: line markers of loops with the for header over several lines:
   the step's line (the closing parenthesis's), the line at a rotated
   loop's top, a body that is a loop itself, a while unrolled whole, the
   final value of a counter unrolled whole */
int g, h; int ga[8]; void f(int);
void r1(void)
{
    int i;
    for (
         i = 0;
         i < g;
         i++
        )
        f(i);
}
void r2(void)
{
    int i, j;
    for (i = 0;
         i < g;
         i++)
        for (j = 0;
             j < h;
             j++)
            f(j);
}
void r3(void) { int i; for (i = 0; i < g; i++) while (h) f(i); }
void r4(void)
{
    int i;
    i = 0;
    while (i < 3) {
        g += ga[i];
        i++;
    }
}
int r5(void)
{
    int i;
    for (i = 0;
         i < 3;
         i++)
        g += i;
    return i;
}
