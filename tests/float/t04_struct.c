struct D { long a, b; };
struct E { int i; struct D d; } *pe;
struct D sx, sa[4], *ps; int i;
void f1(void) { sx = pe->d; }
void f2(void) { sx = sa[i]; }
void f3(struct D *p) { sx = p[2]; }
void f4(void) { pe->d = sx; }
void f5(void) { sa[i] = sx; }
void f6(void) { sa[i] = pe->d; }
