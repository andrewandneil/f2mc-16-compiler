/* _doprnt: the formatting engine of the printf family (C90 7.9.6.1).
 * SPDX-License-Identifier: MIT
 *
 * Output goes to a stream, or to a string when stream is NULL. Where the
 * standard leaves the result open this follows the original library
 * (asm/LIB-NOTES.md, "printf"): a conversion it does not know is copied
 * to the output as written, after taking the arguments its '*'s ask for;
 * %p prints 0x and four upper-case hex digits, and ignores precision and
 * the 0 flag; % takes a width. The count of characters is also left in
 * _ptr_file->info1. %e, %f and %g make their digits as the original does
 * (asm/LIB-NOTES.md, "Floating point"), so that they print the same. */
#include <stdarg.h>
#include "_stdio.h"
#include "_float.h"

#define FMINUS  0x01
#define FPLUS   0x02
#define FSPACE  0x04
#define FHASH   0x08
#define FZERO   0x10

struct out {
    FILE *f;
    char *s;            /* NULL with f NULL: only count */
    int n;
};

static void put(struct out *o, int c)
{
    if (o->f != NULL)
        fputc(c, o->f);
    else if (o->s != NULL)
        *o->s++ = (char)c;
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

/* --- floating point ---------------------------------------------------- */

/* The decimal digits of a double: d[0] d[1] ... with the point after d[0],
   times 10^e. The value is first scaled into [1, 10) by a power of ten,
   and the digits are then the exact expansion of the scaled double (it
   ends within 61 digits); this is how the original makes them. */
#define NDIG 64

struct flt {
    char d[NDIG];
    int e;
};

static void digits(struct flt *f, double x)
{
    union _dbl u;
    unsigned int w[4];
    unsigned long t;
    int i, k, sh;
    long b;

    u.d = x;
    f->e = 0;
    if (_DEXP(u) == 0) {
        /* zero. A denormal whose top word is not 0 counts as zero too;
           with a top word 0 the original prints its fraction bits as a
           fraction of 2^56, times 10^0 */
        if ((u.w[3] & 0x7FFF) != 0)
            u.w[3] = u.w[2] = u.w[1] = u.w[0] = 0;
        w[3] = u.w[3] << 4 | u.w[2] >> 12;
        w[2] = u.w[2] << 4 | u.w[1] >> 12;
        w[1] = u.w[1] << 4 | u.w[0] >> 12;
        w[0] = u.w[0] << 4;
        goto expand;
    }
    /* the estimate floor(E log10 2), as (E * 1233) >> 12 */
    b = (long)(_DEXP(u) - 1023) * 1233;
    f->e = (int)(b >= 0 ? b >> 12 : -((-b + 4095) >> 12));
    if (x < 0.0)
        x = -x;
    if (f->e > 0)
        x /= _fpow10(f->e);
    else if (f->e < 0)
        x *= _fpow10(-f->e);
    while (x >= 10.0) {
        x /= 10.0;
        f->e++;
    }
    while (x < 1.0) {
        x *= 10.0;
        f->e--;
    }
    /* w: the 53-bit mantissa as a number with 60 bits after the point */
    u.d = x;
    w[3] = (u.w[3] & 0x000F) | 0x0010;
    w[2] = u.w[2];
    w[1] = u.w[1];
    w[0] = u.w[0];
    for (sh = _DEXP(u) - 1023 + 8; sh > 0; sh--) {
        w[3] = (w[3] << 1) | (w[2] >> 15);
        w[2] = (w[2] << 1) | (w[1] >> 15);
        w[1] = (w[1] << 1) | (w[0] >> 15);
        w[0] <<= 1;
    }
expand:
    for (i = 0; i < NDIG; i++) {
        f->d[i] = (char)(w[3] >> 12);
        w[3] &= 0x0FFF;
        t = 0;
        for (k = 0; k < 4; k++) {
            t += (unsigned long)w[k] * 10;
            w[k] = (unsigned int)t;
            t >>= 16;
        }
    }
}

/* keeps the first n digits, rounding half up on the decimal digits; a
   carry out of the first makes 1 and raises e */
static void round(struct flt *f, int n)
{
    int i, up;

    if (n < 0 || n >= NDIG)
        return;
    up = f->d[n] >= 5;
    for (i = n; i < NDIG; i++)
        f->d[i] = 0;
    if (!up)
        return;
    for (i = n - 1; i >= 0; i--) {
        if (++f->d[i] < 10)
            return;
        f->d[i] = 0;
    }
    f->d[0] = 1;
    f->e++;
}

static int dig(const struct flt *f, int i)
{
    return i >= 0 && i < NDIG ? f->d[i] + '0' : '0';
}

/* The characters of a conversion after the sign: style 'e' (or 'E') puts
   the digits d[0] . d[1] ... d[prec] and the exponent, style 'f' the
   value with prec digits after the point. */
static void fbody(struct out *o, const struct flt *f, int style, int prec, int point)
{
    int i, e;

    if (style == 'f') {
        if (f->e < 0)
            put(o, '0');
        for (i = 0; i <= f->e; i++)
            put(o, dig(f, i));
        if (point)
            put(o, '.');
        for (i = 1; i <= prec; i++)
            put(o, dig(f, f->e + i));
        return;
    }
    put(o, dig(f, 0));
    if (point)
        put(o, '.');
    for (i = 1; i <= prec; i++)
        put(o, dig(f, i));
    put(o, style);
    e = f->e;
    if (e < 0) {
        put(o, '-');
        e = -e;
    } else
        put(o, '+');
    if (e >= 100)
        put(o, e / 100 + '0');
    put(o, e / 10 % 10 + '0');
    put(o, e % 10 + '0');
}

static void fconv(struct out *o, double x, int conv, int width, int prec, int flags)
{
    struct flt f;
    struct out c;
    union _dbl u;
    const char *t = NULL;
    int sign = 0, style, point, len, i;

    u.d = x;
    if (_DEXP(u) == 0x7FF) {
        /* Inf and NaN, padded like numbers; a NaN is never negative */
        if ((u.w[3] & 0x000F) != 0 || u.w[2] != 0 || u.w[1] != 0 || u.w[0] != 0)
            t = "NaN";
        else {
            t = "Inf";
            if (_DSIGN(u))
                sign = '-';
        }
    } else if (_DSIGN(u))
        sign = '-';
    if (sign == 0)
        sign = flags & FPLUS ? '+' : flags & FSPACE ? ' ' : 0;
    if (prec < 0)
        prec = 6;
    style = conv | 0x20;
    if (t == NULL) {
        digits(&f, x);
        if (style == 'e')
            round(&f, prec + 1);
        else if (style == 'f')
            round(&f, f.e + 1 + prec);
        else {
            /* %g: the style by the exponent before rounding (the original;
               C90 says after), the digits after the point by the exponent
               after it, then trailing zeros dropped unless # */
            if (prec == 0)
                prec = 1;
            i = f.e;
            round(&f, prec);
            if (i < -4 || i >= prec) {
                style = 'e';
                prec--;
                if (!(flags & FHASH))
                    while (prec > 0 && f.d[prec] == 0)
                        prec--;
            } else {
                style = 'f';
                prec -= f.e + 1;        /* after rounding, though */
                if (prec < 0)
                    prec = 0;
                if (!(flags & FHASH))
                    while (prec > 0 && dig(&f, f.e + prec) == '0')
                        prec--;
            }
        }
        if (style == 'e' && conv <= 'Z')
            style = 'E';
    }
    point = prec > 0 || (flags & FHASH);
    /* the length first, for the padding */
    c.f = NULL;
    c.s = NULL;
    c.n = sign != 0;
    if (t != NULL)
        c.n += 3;
    else
        fbody(&c, &f, style, prec, point);
    len = c.n;
    if (!(flags & (FMINUS | FZERO)))
        pad(o, ' ', width - len);
    if (sign)
        put(o, sign);
    if ((flags & (FMINUS | FZERO)) == FZERO)
        pad(o, '0', width - len);
    if (t != NULL)
        for (i = 0; i < 3; i++)
            put(o, t[i]);
    else
        fbody(o, &f, style, prec, point);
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
            /* long double is double */
            fconv(&o, va_arg(ap, double), c, width, prec, flags);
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
