float gff, gf2; float *pf; double gdd;
float q1(float a) { return (gff - a); }
float q2(float a) { return (a - (gff - a)); }
float q3(float a) { return ((-a) - (gff - a)); }
float q4(float a) { return ((-a) - gff); }
float q5(float a) { return (gf2 * (gff - a)); }
float q6(float a) { return ((-a) * (gff + a)); }
