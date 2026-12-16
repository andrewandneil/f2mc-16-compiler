/* -O 4 condsplit through global pointers and members; if/else arms
   storing through the same pointer (RW4 spans joined by cross-jumping). */
int ga, gb, *gp; float x, y, *gfp;
struct T { int m; float f; } *pt;
struct U { int m; float f; int n; } *pu;
struct B { unsigned a:3; unsigned b:5; };
void t1(int k) { pt->m = k ? ga : gb; }
void t2(int k) { *gp = k ? ga : gb; }
void t3(int k) { *gfp = k ? y : x; }
void t4(int k) { pt->f = k ? y : x; }
void t5(int k) { gp[1] = k ? ga : gb; }
void t6(int k) { gfp[2] = k ? y : x; }
void m1(int k, struct U *p) { p->m = k ? ga : gb; }
void m2(int k, struct U *p) { p->f = k ? y : x; }
void m3(int k, struct U *p) { p->n = k ? ga : gb; }
void m4(int k, struct B *p) { p->b = k ? ga : gb; }
void m5(int k) { pu->n = k ? 3 : ga; }
void m6(int k, struct U *p) { struct U *q = p; q->n = k ? ga : 7; }
void w1(int k, struct U *p) { if (k) p->n = ga; else p->n = gb; }
void w2(int k, int *p) { if (k) p[3] = ga; else p[3] = gb; }
