/* an if-else whose then arm is a bare return: not a tail return optimized either, the exit's label numbered before the if's end (NOO1THRET); a member kept over an exiting if's test into the else arm (NOPMIFE), a global struct's or a global pointer's member too (NOPMIFG, NOPMRIGHTG) */
typedef struct { unsigned char *buf; unsigned r, w, n, mask; } F;
int g; unsigned gr; F gf; F *gp;
int y1(int a) { if (a == 3) return 1; else return a + 2; }
int y2(int a) { if (a == 3) return 1; else g = a; return 4; }
int y3(int a) { if (a == 3) g = 1; else return a + 2; return 5; }
int y4(int a) { if (a == 3) { g = 2; return 1; } else { g = 3; return a + 2; } }
int y5(int a) { if (a == 3) return 1; else if (a == 4) return 2; else return 3; }
void y6(int a) { if (a == 3) return; else g = a; }
int d5(F *f) { if (f->mask == 3) return 1; else return f->mask + 2; }
int d6(void) { if (gf.mask == 3) return 1; return gf.mask + gf.r; }
int d7(void) { if (gp->mask == 3) return 1; return gp->mask + gp->r; }
