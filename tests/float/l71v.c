double gd[4]; int gi; double g1(double);
void v1(double b, int k)
{
    double x0 = b * 3.0;
    if (k) {
        x0 = b;
    }
    gd[0] = b;
}
void v2(double b, int k)
{
    double x0 = b * 3.0;
    if (k)
        x0 = b;
    else
        x0 = b * b;
    gd[0] = b;
}
void v3(double b, int k)
{
    double x0 = b * 3.0;
    if (k)
        x0 = b;
    x0 = b * 2.0;
    gd[0] = b;
}
void v4(double b, int k)
{
    double x0 = g1(b);
    if (k)
        x0 = b;
    gd[0] = b;
}
void v5(double b, int k)
{
    double x0 = b * 3.0;
    if (gi++)
        x0 = b;
    gd[0] = b;
}
void v6(double b, int k)
{
    double x0 = b * 3.0;
    if (k)
        x0 = g1(b);
    gd[0] = b;
}
void v7(double b, int k)
{
    double x0 = b * 3.0;
    if (k)
        x0 = b;
    gd[0] = x0;
}
void v8(double b, int k)
{
    double x0 = b * 3.0;
    if (k)
        if (gi)
            x0 = b;
    gd[0] = b;
}
void v9(double b, int k)
{
    double x0 = b * 3.0;
    while (k--)
        if (gi)
            x0 = b;
    gd[0] = b;
}
void v10(double b, int k)
{
    double x0 = b * 3.0;
    if (k)
        x0 += b;
    gd[0] = b;
}
