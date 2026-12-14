struct S { int i; double d; float f; } *ps; unsigned gu; float hf;
void f8(float a) { a = ps->f / ((float)gu + a); hf = a; }
void f9(float a) { hf = ps->f - ((float)gu * a); }
