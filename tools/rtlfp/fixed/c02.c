#include "t.h"
double a = 1.5, b = -2.25, r;
float f = 3.5f;
int i = -7; unsigned u = 40000u; long l = -100000L; unsigned long ul = 3000000000UL;
void main(void)
{
    r = a + b; obuf(&r, 8);
    r = a - b; obuf(&r, 8);
    r = a * b; obuf(&r, 8);
    r = a / b; obuf(&r, 8);
    ob(a < b); ob(a == b); ob(!a);
    i = a; ow(i); u = a * 1000.0; ow(u); l = b * 1e6; ol(l); ul = a * 1e9; ol(ul);
    f = a; ol(*(unsigned long *)&f);
    r = i; obuf(&r, 8); r = u; obuf(&r, 8); r = l; obuf(&r, 8); r = ul; obuf(&r, 8);
    r = f; obuf(&r, 8);
    halt();
}
