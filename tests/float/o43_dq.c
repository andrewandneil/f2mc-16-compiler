double gd0, gd1; char gc; float gf0;
void g1(float a, double b) { gd0 = (double)a * (gc ? b : 2.0); }
void g2(float a, double b) { gd0 = b * (gc ? b : 2.0); }
void g3(float a, double b) { gd0 = gd1 * (gc ? b : 2.0); }
void g4(float a, double b) { gd0 = (b + 1.0) * (gc ? b : 2.0); }
void g5(float a, double b) { gd0 = (double)a - (gc ? b : 2.0); }
void g6(float a, double b) { gf0 = (double)a * (gc ? b : 2.0); }
