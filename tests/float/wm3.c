typedef unsigned long u32; typedef unsigned int u16;
extern void fill(u16 *, u16 *);
u16 out[8];
void g(void)
{
    u16 x[4], y[4], p[8];
    u32 t, c;
    int i, j;
    fill(x, y);
    for (i = 0; i < 8; i++)
        p[i] = 0;
    for (i = 0; i < 4; i++) {
        c = 0;
        for (j = 0; j < 4; j++) {
            t = (u32)x[i] * y[j] + p[i + j] + c;
            p[i + j] = (u16)t;
            c = t >> 16;
        }
        p[i + 4] = (u16)c;
    }
    for (i = 0; i < 8; i++)
        out[i] = p[i];
}
