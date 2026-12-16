struct CP { unsigned int cob; unsigned char rtr; unsigned char d[11]; } cpd[8];
unsigned char cnt[2][8];
unsigned long od;
unsigned long getod(unsigned int, unsigned char, void **, unsigned char *, unsigned char);
void fsend(unsigned char, struct CP *);
unsigned char sy(unsigned char bus) {
  unsigned char pn = 0, st = 1; unsigned char *ptt = 0; unsigned long *pw; unsigned char sz;
  while (pn < 8) {
    if (st == 1) { ptt = &cnt[1][pn]; st = 4; }
    if (st == 4) {
      if ((*ptt >= 1) && (*ptt <= 240) && (++cnt[bus][pn] >= *ptt)) {
        cnt[bus][pn] = 0;
        od = getod(0x1800 + pn, 1, (void **)&pw, &sz, 0);
        if (od == 0) { *(unsigned long *)&cpd[pn].cob = *pw; cpd[pn].rtr = 0; fsend(bus, &cpd[pn]); }
        pn++; st = 3;
      } else { pn++; st = 1; }
    }
    if (st == 3) st = 1;
  }
  return 0;
}
