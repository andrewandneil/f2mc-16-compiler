/* l78s: -O 4, a conditional stored through a parameter's pointer: made
   an if-else, its store after the join (MOVW A, p; MOVW @AL, AH) */
int ga, gb, gc;
void s1(int k, int *p) { *p = k ? ga : gb; }
void s2(int k, int *p) { *p = k ? 1 : 2; }
void s3(int k, int *p) { *p = k ? ga : gb; gc = 1; }
void s4(int *p, int k) { *p = k ? ga : gb; }
void s5(int k, int *p) { p[1] = k ? ga : gb; }
void s6(int k, int *p)
{
    *p = k ? ga : gb;
    gc = *p;
}
void s7(int k, char *p) { *p = k ? 'a' : 'b'; }
