/* test driver helpers: output to the emulator's test port */
#define TOUT (*(volatile unsigned char *)0xFFF0)
#define THALT (*(volatile unsigned char *)0xFFF2)
static void ob(unsigned char b) { TOUT = b; }
static void ow(unsigned int w) { ob((unsigned char)w); ob((unsigned char)(w >> 8)); }
static void ol(unsigned long l) { ow((unsigned int)l); ow((unsigned int)(l >> 16)); }
static void os(const char *s) { for (;;) { ob(*s); if (!*s) break; s++; } }
static void obuf(const void *p, unsigned int n) { const unsigned char *q = p; while (n--) ob(*q++); }
static void halt(void) { THALT = 0; for (;;) ; }
/* tags: 0xEE, id, so a difference can be placed (case = count of tag 0) */
static void tag(unsigned char id) { ob(0xEE); ob(id); }
