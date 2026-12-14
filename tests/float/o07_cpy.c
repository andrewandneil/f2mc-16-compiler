struct S { char c; float f; double d; int i; } gs; double gd[4];
void y1(int k) { gd[(k + 2) & 3] = gs.d; }
void y2(int k) { gd[k] = gs.d; }
void y3(int k) { gd[1] = gs.d; }
