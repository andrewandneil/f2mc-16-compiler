double b, c, d, e; float gff, a; int gi;
void p1(void) { d = (double)gi + ((b * c) + (double)gi); d = (b * c) + (double)gi; d = (b * c) + (double)gi; }
void p2(void) { d = ((b * c) + (double)gi) + (double)gi; d = (b * c) + (double)gi; d = (b * c) + (double)gi; }
void p3(void) { d = (double)gi + ((b * c) + (double)gi); d = (b * c) - (double)gi; d = (b * c) - (double)gi; }
void p4(void) { d = (b * c) + (double)gi; d = (b * c) + (double)gi; d = (double)gi + ((b * c) + (double)gi); d = (b * c) + (double)gi; }
void p6(void) { d = b - (double)gi; d = (b * c) + (double)gi; d = (b * c) + (double)gi; }
void t3(void) { d = (b * c) + (double)gi; d = b - (double)gi; d = b - (double)gi; d = (b * c) + (double)gi; }
double u2(void) { return ((b * c) + (double)gi) * ((b * d) + (double)gi); }
double u5(void) { return ((b * c) + (double)gi) * ((b * d) + (double)gi) + ((b * d) + (double)gi); }
double s6(void) { return ((b * c) - (double)gi) - (double)gi; }
void q1(void) { d = (b * c) + (double)gff; d = (b * c) + (double)gff; d = (b * c) + (double)gff; }
