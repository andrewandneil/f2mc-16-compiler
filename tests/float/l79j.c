/* x & 0xFF of a word in a register: the word read, ZEXT (MOV A, RWn
   is no instruction); the kept test value of lib fgetc */
struct s { int a; char *b; int rs; int no; };
int n1(struct s *p) { int n; if (p->rs != 0) { n = p->rs & 0xFF; p->rs = 0; return n; } return -1; }
int n2(struct s *p) { int n; if (p->rs != 0) { n = p->rs & 0xFF; return n; } return -1; }
int gy;
void n3(struct s *p) { if (p->rs) gy = p->rs & 0xFF; }
void n4(struct s *p) { if (p->rs) gy = (unsigned char)p->rs; }
void n5(struct s *p) { if (p->rs) gy = p->rs & 0x7F; }
int g1, g2, g3;
int ext(int);
void rr1(int a) { int x = ext(a); g1 = x & 0xFF; g2 = x; g3 = x + 1; ext(x); }
void rr2(int a) { register int x = a * 3; g1 = x & 0xFF; g2 = x & 0xFF; g3 = x; }
int rr3(int a) { int x = a; int i; for (i = 0; i < 4; i++) { g1 = x & 0xFF; x = ext(x); } return x; }
