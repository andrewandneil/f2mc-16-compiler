#include "t.h"
static const unsigned long PA[14] = {0x00800000UL,0x00800000UL,0x00C00000UL,0x00FFFFFFUL,0x01000000UL,0x00800001UL,0x00900000UL,0x3F7FFFFFUL,0x3F000000UL,0x3F2AAAABUL,0x3F000001UL,0x3E800000UL,0x3F7FFFFEUL,0x3F600000UL};
static const unsigned long PB[14] = {0x3F7FFFFFUL,0x3F000000UL,0x3F2AAAABUL,0x3F000001UL,0x3E800000UL,0x3F7FFFFEUL,0x3F600000UL,0x00800000UL,0x00800000UL,0x00C00000UL,0x00FFFFFFUL,0x01000000UL,0x00800001UL,0x00900000UL};
static const unsigned long DA[5] = {0x00800000UL,0x00800000UL,0x00FFFFFFUL,0x3F800000UL,0x3F800000UL};
static const unsigned long DB[5] = {0x3F800001UL,0x40000000UL,0x40000000UL,0x7F000000UL,0x7E800000UL};
static const unsigned long SA[3] = {0x00EDC634UL,0x00800001UL,0x01000000UL};
static const unsigned long SB[3] = {0x80800000UL,0x80800000UL,0x80800001UL};
float a, b, r;
void main(void) { int k;
 for (k=0;k<14;k++){ *(unsigned long*)&a=PA[k]; *(unsigned long*)&b=PB[k]; r=a*b; ol(*(unsigned long*)&r);}
 for (k=0;k<5;k++){ *(unsigned long*)&a=DA[k]; *(unsigned long*)&b=DB[k]; r=a/b; ol(*(unsigned long*)&r);}
 for (k=0;k<3;k++){ *(unsigned long*)&a=SA[k]; *(unsigned long*)&b=SB[k]; r=a+b; ol(*(unsigned long*)&r);}
 halt(); }
