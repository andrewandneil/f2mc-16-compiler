unsigned gu; unsigned long gl; int si; long sl;
void ow(unsigned w);
void f1(unsigned long l) { ow((unsigned int)(l >> 16)); }
void f2(unsigned long l) { gu = (unsigned int)(l >> 16); }
void f3(long l) { ow((unsigned)(l >> 16)); }
void f4(unsigned long l) { ow(l >> 16); }
