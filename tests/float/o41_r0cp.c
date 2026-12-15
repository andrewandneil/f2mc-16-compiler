struct T { int a[4]; };
struct S { int i; struct T t; };
struct S gs; struct T gt; long gl; int gf[4];
void f0(int k)
{
    gs.t = gt;
    gl = k;
    gf[k & 3] = k;
}
