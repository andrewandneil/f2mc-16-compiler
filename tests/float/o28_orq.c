float gff;
void q1(float a, double b, int k) { gff = ((b / ((double)k)) - ((b || a) ? (a - b) : ((float)a))); }
void q2(float a, double b, int k) { gff = ((b || a) ? (a - b) : ((float)a)); }
void q3(float a, double b, int k) { gff = b - ((b || a) ? (a - b) : ((float)a)); }
void q4(float a, double b, int k) { gff = b - ((b && a) ? (a - b) : ((float)a)); }
