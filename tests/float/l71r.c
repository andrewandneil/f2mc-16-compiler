double gd[4]; int gi;
void r1(double b, int k)
{
    double x0 = b * 3.0;
    if (k)
        x0 = b;
    gd[0] = b;
}
void r2(double b, int k)
{
    double x0;
    while (k--)
        x0 = b;
}
void r3(int b, int k)
{
    int x0 = b * 3;
    if (k)
        x0 = b;
    gi = b;
}
void r4(double b, int k)
{
    double x0 = b * 3.0;
    if (k)
        x0 = b;
    else
        gi = 1;
    gd[0] = b;
}
void r5(float b, int k)
{
    float x0 = b * 3.0f;
    if (k)
        x0 = b;
    gd[0] = b;
}
void r6(double b, int k)
{
    double x0 = b * 3.0;
    if (k) {
        gi = 2;
        x0 = b;
    }
    gd[0] = b;
}
