#include "t.h"
float a, b, r; double da, db, dr; int i; long l; unsigned u; unsigned long ul;
void main(void) {
    a = 1.5f; b = 2.25f;
    r = a + b; ol(*(unsigned long *)&r);
    r = a * b; ol(*(unsigned long *)&r);
    r = a / b; ol(*(unsigned long *)&r);
    r = a - b; ol(*(unsigned long *)&r);
    ob(a < b); ob(a > b); ob(a == b);
    i = a; ow(i); l = b; ol(l);
    i = -7; r = i; ol(*(unsigned long *)&r);
    da = 1.5; db = 2.25;
    dr = da + db; obuf(&dr, 8);
    dr = da * db; obuf(&dr, 8);
    dr = da / db; obuf(&dr, 8);
    ob(da < db);
    r = da; ol(*(unsigned long *)&r);
    dr = a; obuf(&dr, 8);
    i = db; ow(i);
    halt();
}
