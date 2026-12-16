typedef struct { unsigned int st, end, count; } PS;
PS gq[3];
static PS tq[3];
void m1(unsigned char n) { if (gq[n].count == 0) return; gq[n].st++; gq[n].count--; }
void m2(int n) { if (tq[n].count == 0) return; tq[n].st++; tq[n].count--; }
void m3(unsigned char n) { if (tq[n].end == 0) return; tq[n].st++; tq[n].end--; }
unsigned char snd(unsigned char);
void k1(unsigned char n) { unsigned char r; if (tq[n].count == 0) return; r = snd(31); if (r == 1) { tq[n].st++; tq[n].count--; } }
void k2(unsigned char n) { if (tq[n].count == 0) return; snd(31); tq[n].st++; tq[n].count--; }
void k3(unsigned char n) { if (tq[n].count == 0) return; tq[n].st++; tq[n].count--; }
