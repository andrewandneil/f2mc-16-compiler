int i, j, k;
void a1(void) { i = j && k; }
void a2(void) { i = !j; i = j && k; }
void a3(void) { i = j && k; i = j || i; }
