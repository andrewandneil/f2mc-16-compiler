/* l78n: a sum with two added operations and a conversion, a `-` in it:
   the operations applied latest made first */
double a, b, c, d, gd[4], *p; float fa; int gi;
double s1(void) { return (((gd[1] * a) + a) - (double)fa) + ((c * b) - a); }
double s2(void) { return (((gd[1] * a) + a) - (double)fa) - (a - (c * b)); }
double s3(void) { return ((gd[1] * a) + a) - (a - (c * b)); }
double s4(void) { return (((gd[1] * a) + a) - (double)fa) + (c * b); }
double s5(void) { return ((gd[1] * a) - (double)fa) + (c * b); }
double s6(void) { return ((gd[1] * a) + (double)fa) + (c * b); }
double s7(void) { return ((gd[1] * a) + (double)fa) - (a - (c * b)); }
double s8(void) { return (((gd[1] * a) + a) + (double)fa) - (a - (c * b)); }
double s9(void) { return (((gd[1] * a) + b) - (double)fa) - (d - (c * b)); }
