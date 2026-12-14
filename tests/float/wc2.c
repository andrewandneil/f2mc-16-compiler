typedef unsigned long u32; typedef unsigned int u16;
u32 f(u32 ma, u32 mb)
{
    u32 ll, mid, m;
    u16 ah, al, bh, bl;
    ah = (u16)(ma >> 16);
    al = (u16)ma;
    bh = (u16)(mb >> 16);
    bl = (u16)mb;
    ll = (u32)al * bl;
    mid = (u32)ah * bl + (u32)al * bh;
    m = ((u32)ah * bh << 16) + mid + (ll >> 16);
    if ((u16)ll)
        m |= 1;
    return m;
}
