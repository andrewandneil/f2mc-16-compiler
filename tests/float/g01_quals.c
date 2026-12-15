typedef void T_void;
typedef volatile int VI;
typedef const int CI;
typedef volatile unsigned char VC;
const volatile int a1;
volatile const int a2;
const VI a3;
volatile CI a4;
extern const VC a5;
static T_void f1(T_void) { }
void g(void) { f1(); a1; a5; }
