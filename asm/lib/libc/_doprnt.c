/* _doprnt: the formatting engine of the printf family (C90 7.9.6.1).
 * SPDX-License-Identifier: MIT
 *
 * Output goes to a stream, or to a string when stream is NULL. Where the
 * standard leaves the result open this follows the original library
 * (asm/LIB-NOTES.md, "printf"): a conversion it does not know is copied
 * to the output as written, after taking the arguments its '*'s ask for;
 * %p prints 0x and four upper-case hex digits, and ignores precision and
 * the 0 flag; % takes a width. The count of characters is also left in
 * _ptr_file->info1. Floating-point conversions are not done yet: their
 * argument is taken and nothing is printed. */
#include <stdarg.h>
#include "_stdio.h"

#define FMINUS  0x01
#define FPLUS   0x02
#define FSPACE  0x04
#define FHASH   0x08
#define FZERO   0x10

struct out {
    FILE *f;
    char *s;
    int n;
};

static void put(struct out *o, int c)
{
    if (o->f != NULL)
        fputc(c, o->f);
    else {
        *o->s = (char)c;
        o->s = o->s + 1;    /* fcc907 miscompiles *p->m++ with far data (LIB-NOTES.md) */
    }
    o->n++;
}

static void pad(struct out *o, int c, int n)
{
    while (n-- > 0)
        put(o, c);
}

/* text of len characters in a field of width */
static void field(struct out *o, const char *t, int len, int width, int flags)
{
    int i;

    if (!(flags & FMINUS))
        pad(o, ' ', width - len);
    for (i = 0; i < len; i++)
        put(o, t[i]);
    if (flags & FMINUS)
        pad(o, ' ', width - len);
}

static void number(struct out *o, unsigned long v, int neg, int base, int upper,
                   int width, int prec, int flags, int conv)
{
    char digits[12], pre[3];
    const char *hex = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    int nd = 0, np = 0, i, zeros, len, given = prec >= 0;

    while (v != 0) {
        digits[nd++] = hex[(int)(v % (unsigned)base)];
        v /= (unsigned)base;
    }
    if (prec < 0)
        prec = 1;
    if (conv == 'd' || conv == 'i') {
        if (neg)
            pre[np++] = '-';
        else if (nd == 0 && prec == 0)
            ;   /* no characters at all, not even the sign (as the original) */
        else if (flags & FPLUS)
            pre[np++] = '+';
        else if (flags & FSPACE)
            pre[np++] = ' ';
    } else if (flags & FHASH) {
        if (base == 8 && prec <= nd)
            prec = nd + 1;
        else if (base == 16 && nd > 0) {
            pre[np++] = '0';
            pre[np++] = (char)(upper ? 'X' : 'x');
        }
    }
    zeros = prec > nd ? prec - nd : 0;
    len = np + zeros + nd;
    if ((flags & (FZERO | FMINUS)) == FZERO && !given && len < width) {
        zeros += width - len;
        len = width;
    }
    if (!(flags & FMINUS))
        pad(o, ' ', width - len);
    for (i = 0; i < np; i++)
        put(o, pre[i]);
    pad(o, '0', zeros);
    while (nd > 0)
        put(o, digits[--nd]);
    if (flags & FMINUS)
        pad(o, ' ', width - len);
}

int _doprnt(FILE *stream, char **sp, const char *fmt, va_list ap)
{
    struct out o;
    const char *start;
    int flags, width, prec, len, c;
    unsigned long v;
    char ch, *s;

    o.f = stream;
    o.s = sp != NULL ? *sp : NULL;
    o.n = 0;
    while ((c = *fmt++) != '\0') {
        if (c != '%') {
            put(&o, c);
            continue;
        }
        start = fmt - 1;
        flags = 0;
        for (;; fmt++) {
            if (*fmt == '-') flags |= FMINUS;
            else if (*fmt == '+') flags |= FPLUS;
            else if (*fmt == ' ') flags |= FSPACE;
            else if (*fmt == '#') flags |= FHASH;
            else if (*fmt == '0') flags |= FZERO;
            else break;
        }
        width = 0;
        if (*fmt == '*') {
            fmt++;
            width = va_arg(ap, int);
            if (width < 0) {
                flags |= FMINUS;
                width = -width;
            }
        } else {
            while (*fmt >= '0' && *fmt <= '9')
                width = width * 10 + (*fmt++ - '0');
        }
        prec = -1;
        if (*fmt == '.') {
            fmt++;
            prec = 0;
            if (*fmt == '*') {
                fmt++;
                prec = va_arg(ap, int);
                if (prec < 0)
                    prec = -1;
            } else {
                while (*fmt >= '0' && *fmt <= '9')
                    prec = prec * 10 + (*fmt++ - '0');
            }
        }
        len = 0;
        if (*fmt == 'h' || *fmt == 'l' || *fmt == 'L')
            len = *fmt++;
        c = *fmt++;
        switch (c) {
        case 'd':
        case 'i':
            if (len == 'l') {
                long l = va_arg(ap, long);
                v = l < 0 ? -(unsigned long)l : (unsigned long)l;
                number(&o, v, l < 0, 10, 0, width, prec, flags, c);
            } else {
                int i = va_arg(ap, int);
                if (len == 'h')
                    i = (short)i;
                v = i < 0 ? -(unsigned long)(long)i : (unsigned long)i;
                number(&o, v, i < 0, 10, 0, width, prec, flags, c);
            }
            break;
        case 'o':
        case 'u':
        case 'x':
        case 'X':
            if (len == 'l')
                v = va_arg(ap, unsigned long);
            else if (len == 'h')
                v = (unsigned short)va_arg(ap, unsigned int);
            else
                v = va_arg(ap, unsigned int);
            number(&o, v, 0, c == 'o' ? 8 : c == 'u' ? 10 : 16, c == 'X', width, prec, flags, c);
            break;
        case 'p':
            /* %lp, and %p with far data (compact, large: _FARDATA from
               mklib.py): a far pointer, 8 digits (as the original) */
#ifdef _FARDATA
            if (1) {
#else
            if (len == 'l') {
#endif
                v = va_arg(ap, unsigned long);
                c = 8;
            } else {
                v = (unsigned long)(unsigned int)va_arg(ap, void *);
                c = 4;
            }
            if (!(flags & FMINUS))
                pad(&o, ' ', width - 2 - c);
            put(&o, '0');
            put(&o, 'x');
            number(&o, v, 0, 16, 1, 0, c, 0, 'X');
            if (flags & FMINUS)
                pad(&o, ' ', width - 2 - c);
            break;
        case 'c':
            ch = (char)va_arg(ap, int);
            field(&o, &ch, 1, width, flags);
            break;
        case 's':
            s = va_arg(ap, char *);
            for (c = 0; (prec < 0 || c < prec) && s[c] != '\0'; c++)
                ;
            field(&o, s, c, width, flags);
            break;
        case '%':
            ch = '%';
            field(&o, &ch, 1, width, flags);
            break;
        case 'n':
            if (len == 'l')
                *va_arg(ap, long *) = o.n;
            else if (len == 'h')
                *va_arg(ap, short *) = (short)o.n;
            else
                *va_arg(ap, int *) = o.n;
            break;
        case 'e': case 'E': case 'f': case 'g': case 'G':
            /* skip the double (8 bytes, long double too); fcc907 cannot
               name the type until floating point is merged */
            ap += 8;
            break;
        default:
            if (c == '\0')
                fmt--;
            while (start < fmt)
                put(&o, *start++);
            break;
        }
    }
    if (sp != NULL)
        *sp = o.s;
    _ptr_file->info1 = o.n;
    return o.n;
}
