struct T { int i; float f; double d; } *ps; float gf, *pf; float gg;
float b1(float a) { return ps->f + a; }
float b2(float a) { return (float)ps->f + a; }
float b3(float a) { gg = ps->f + a; return a; }
float b4(float a) { return a + ps->f; }
float b5(float a) { return *pf + a; }
float b6(float a) { return pf[1] + a; }
float b7(float a) { return ps->f * a; }
float b8(float a) { return ps->f + gf; }
