typedef struct { unsigned int st, end, count; } PS;
volatile static PS tps[3];
unsigned char snd(unsigned char, void *);
void g1(unsigned char n) { unsigned char r; if (n > 2) return; if (tps[n].count == 0) return; r = 0; if (n == 0) r = snd(31, 0); if (n == 1) r = snd(30, 0); if (r == 1) { tps[n].st++; if (tps[n].st == 50) tps[n].st = 0; tps[n].count--; } }
static PS tq[3];
void g2(unsigned char n) { unsigned char r; if (n > 2) return; if (tq[n].count == 0) return; r = snd(31, 0); if (r == 1) { tq[n].st++; if (tq[n].st == 50) tq[n].st = 0; tq[n].count--; } }
