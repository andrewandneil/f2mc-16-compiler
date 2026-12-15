/* a ?: in a dead arm, then live ?:s needing frame temporaries */
float qa, qb; double qd, qe; int qi, qj; long ql;
double q1(float a, double b, int k)
{
    if (!1.0f) { qd = (-b) + (k ? qa : b); } else { qi = 3; }
    return (qi ? 16.3 : b) * ((int)(qa - b) ? 114.0f : a);
}
double q2(float a, double b, int k)
{
    if (0) { qd = (-b) + (k ? qa : b); }
    return (qi ? 2.5 : b) * ((int)(qa - b) ? 7.0f : a);
}
double q3(float a, double b, int k)
{
    if (1) { qi = 4; } else { qd = (-b) + (k ? qa : b); }
    return (qi ? 2.5 : b) * ((int)(qa - b) ? 7.0f : a);
}
int q4(int a, int b, int k)
{
    if (0) { qj = (k ? a : b) * qi; } else { qi = 1; }
    return (qi ? a : b) * (qj ? k : a) + (ql ? b : k);
}
long q5(long a, long b, int k)
{
    if (0) { ql = (k ? a : b) * ql; }
    return (qi ? a : b) * (qj ? ql : a);
}
