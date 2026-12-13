typedef unsigned long u32;
typedef struct { u32 h, l; } dw;
void f(dw *m, const dw *x)
{
    m->h = (((x->h & 0x000FFFFFUL) | 0x00100000UL) << 11) | (x->l >> 21);
}
