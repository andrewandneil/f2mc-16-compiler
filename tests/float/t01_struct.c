struct D { long a, b; };
struct D sp(struct D a, struct D b);
struct D sx, sy;
void f2(void) { sx = sp(sx, sy); }
struct D g2(struct D p, struct D q) { return q; }
struct D g4(int k) { return sx; }
void f5(void) { sx = g4(3); }
