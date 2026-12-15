typedef struct { unsigned int id; unsigned char rtr; unsigned char len; unsigned char data[8]; } Msg;
struct CM { unsigned int idr[16][2]; unsigned char dlcr[16]; unsigned int pad[24]; union { unsigned char b[8]; unsigned int w[4]; } dtr[4]; } cm0, cm1;
Msg stk[2][4];
unsigned char wp[2];
void rcv(unsigned char nc, unsigned char box) {
  Msg *pM; unsigned int i;
  if (nc == 0) {
    pM = &stk[0][wp[0]];
    pM->id = cm0.idr[box][0];
    pM->len = cm0.dlcr[box];
    if (pM->rtr == 0) { for (i = 0; i < pM->len; i++) pM->data[i] = cm0.dtr[box].b[i]; } else pM->len = 0;
  } else {
    pM = &stk[1][wp[1]];
    pM->id = cm1.idr[box][0];
    pM->len = cm1.dlcr[box];
    if (pM->rtr == 0) { for (i = 0; i < pM->len; i++) pM->data[i] = cm1.dtr[box].b[i]; } else pM->len = 0;
  }
}
