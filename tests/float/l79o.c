/* a pointer parameter whose target is changed in place (`*d &= k`) twice:
   kept in a register (NOPRMWD) */
extern volatile unsigned char io;
int gq;
void r1(unsigned char *d) { io = 0; *d &= 0xFE; if (io & 8) *d |= 1; io = 1; }
void r2(unsigned char *d) { *d &= 0xFE; }
void r3(unsigned char *d) { *d += 3; gq = 1; *d -= 1; }
void r4(int *d) { *d &= 0xFE; *d |= 4; }
void r5(int *d, int k) { *d += k; }
