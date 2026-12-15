int g, h; long gl; int ga[8];
void w1(void) { g += 1; g += 2; }
void w2(void) { g += 1; h += 1; g += 2; }
void w3(void) { g += 1; g -= 3; }
void w4(void) { g += h; g += 2; }
void w5(void) { gl += 1; gl += 2; }
void w6(void) { ga[2] += 1; ga[2] += 5; }
void w7(int k) { g += k; g += k; }
void w8(void) { g |= 1; g |= 2; }
void w9(void) { g += 2; g += 3; g += 4; }
