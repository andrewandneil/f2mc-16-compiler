double *pd; unsigned gu; int gi; struct S { double d; } *ps;
void w1(float a, double b) { *pd = gi ? ((-(double)gu) * a) : b; }
void w2(float a, double b) { *pd = gi ? ((-ps->d) * a) : b; }
void w3(float a, double b) { *pd = ((-(double)gu) * a) / (gi ? 2.0 : b); }
void w4(float a, double b) { *pd = ((-(double)gu) * a) - b; }
