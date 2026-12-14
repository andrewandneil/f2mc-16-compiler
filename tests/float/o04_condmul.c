struct S { char c; float f; double d; int i; } gs; long gl;
void c1(float a, double b, int k) { gl = (a * (k ? b : gs.d)); }
double c2(float a, double b, int k) { return (a * (k ? b : gs.d)); }
void c3(float a, double b, int k) { gl = (k ? b : gs.d); }
