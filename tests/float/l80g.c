/* a pointer parameter's word member read in `if (test) return ...;` and again after it: kept in a register set in the test (NOPMEMIF), RW4 with the pointer in RW5 (NOPMIF5), the kept member added after the pointer is loaded (NOPMRIGHT), set straight from memory as an operation's right operand (NOPMSET), no register swap (NOPPLPMIF, NOUBPMIF) */
typedef unsigned char uint8_t; typedef unsigned short uint16_t; typedef signed char int8_t;
typedef struct { unsigned char *buf; unsigned r, w, n, mask; } F;
struct fifo_desc { union { unsigned long *u32ptr; uint16_t *u16ptr; uint8_t *u8ptr; } buffer; volatile uint16_t read_index; volatile uint16_t write_index; uint16_t size; uint16_t mask; };
typedef struct fifo_desc fifo_desc_t;
unsigned gr;
int c1(F *f, unsigned char it)
{
	unsigned w;
	if (((f->w - f->r) & f->mask) == f->n) {
		return 1;
	}
	w = f->w;
	f->buf[w & (f->mask >> 1)] = it;
	w = (w + 1) & f->mask;
	f->w = w;
	return 0;
}
int c3(F *f)
{
	if (f->mask == 3) return 1;
	return f->mask + f->r;
}
int c4(F *f)
{
	int x = f->mask;
	if (x == 3) return 1;
	return f->mask + f->r;
}
int d3(F *f) { if (f->mask == 3) return 1; return f->mask; }
int d4(F *f) { if (f->mask == 3) f->r = 1; return f->mask + f->r; }
int d5(F *f) { if (f->mask == 3) return 1; else return f->mask + 2; }
int d9(F *f) { if (f->mask == 3) return 1; gr = 2; return f->mask + 1; }
int8_t g2(fifo_desc_t *fifo_desc, uint8_t item)
{
	uint16_t write_index;

	if (((fifo_desc->write_index - fifo_desc->read_index) & fifo_desc->mask) == fifo_desc->size) {
		return 1;
	}

	write_index = fifo_desc->write_index;
	fifo_desc->buffer.u8ptr[write_index & (fifo_desc->mask >> 1)] = item;
	write_index = (write_index + 1) & fifo_desc->mask;
	fifo_desc->write_index = write_index;

	return 0;
}
