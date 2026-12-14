struct S { int i; double d; } gs; double gd[4]; int gi;
void f1(float a, double b, int k)
{
    double x0 = 53.0;
    if (k) {
        gd[2] = b;
    } else {
        if ((19 ^ k)) {
            x0 = (a * b);
        } else {
            x0 = b;
        }
    }
    x0 = b * x0;
}
void f2(float a, double b, int k)
{
    double x0 = 53.0;
    if (k)
        gd[2] = b;
    else
        if (gi)
            x0 = (a * b);
        else
            x0 = b;
    x0 = b * x0;
}
