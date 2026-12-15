int i, a, b; long la, lb; float fa, fb;
int fi(int c) { return c ? a : -a; }
float ff(float c) { return c ? fa : -fa; }
long fl(long c) { return c ? la : -la; }
void g1(void) { a = i ? a : b; }
void g2(void) { la = i ? la : lb; }
void g3(void) { fa = i ? fa : fb; }
void g4(void) { fa = i ? fb : fa; }
