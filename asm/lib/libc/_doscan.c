/* _doscan: the scanning engine of the scanf family (C90 7.9.6.2).
 * SPDX-License-Identifier: MIT
 *
 * Input comes from a stream, or from a string when stream is NULL.
 * Integers are taken modulo 2^32 and stored truncated to the argument's
 * size; %x, %o and %u accept a sign; "0x" with no hex digit after it is
 * a matching failure. A conversion that is not known ends the scan as an
 * input failure would. These follow the original library
 * (asm/LIB-NOTES.md, "scanf"). %e, %f and %g (not %E, %G) read a sign, digits with a
 * point and an exponent, and convert them as strtod does. */
#include <ctype.h>
#include <stdarg.h>
#include <stdlib.h>
#include "_stdio.h"

struct in {
    FILE *f;
    const char *s;
    int n;                      /* characters taken, for %n */
    int eof;                    /* end of input seen: read no more */
};

static int get(struct in *in)
{
    int c;

    if (in->eof)
        return EOF;
    if (in->f != NULL)
        c = fgetc(in->f);
    else
        c = *in->s != '\0' ? (unsigned char)*in->s++ : EOF;
    if (c != EOF)
        in->n++;
    else
        in->eof = 1;
    return c;
}

static void unget(struct in *in, int c)
{
    if (c == EOF)
        return;
    if (in->f != NULL)
        ungetc(c, in->f);
    else
        in->s--;
    in->n--;
}

static int hexval(int c)
{
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    return 99;
}

/* Reads an integer of at most width characters (width 0: no limit).
   Returns 1 and the value, 0 on a matching failure, EOF when the input
   ends before a digit (also after a sign or "0x", as the original). */
static int integer(struct in *in, int base, int width, unsigned long *vp)
{
    unsigned long v = 0;
    int c, neg = 0, nd = 0, left = width > 0 ? width : 32767, d;

    c = get(in);
    if (c == EOF)
        return EOF;
    if ((c == '+' || c == '-') && left > 0) {
        neg = c == '-';
        left--;
        c = left > 0 ? get(in) : EOF;
    }
    if ((base == 0 || base == 16) && c == '0' && left > 0) {
        left--;
        nd = 1;
        c = left > 0 ? get(in) : EOF;
        if ((c == 'x' || c == 'X') && left > 0) {
            left--;
            base = 16;
            nd = 0;
            c = left > 0 ? get(in) : EOF;
        } else if (base == 0) {
            base = 8;
        }
    }
    if (base == 0)
        base = 10;
    while (c != EOF && left > 0 && (d = hexval(c)) < base) {
        v = v * (unsigned)base + (unsigned)d;
        nd++;
        left--;
        c = left > 0 ? get(in) : EOF;
    }
    unget(in, c);
    if (nd == 0)
        return in->eof ? EOF : 0;
    *vp = neg ? 0UL - v : v;
    return 1;
}

/* Reads a floating constant of at most width characters (width 0: no
   limit): a sign, digits with at most one point, then e or E, a sign and
   digits. Returns 1 and the value as strtod gives it, 0 on a matching
   failure (no digit, or none after the e), EOF when the input ended
   there. Only what strtod uses is kept: the sign, the first 19
   significant digits and the exponent, so the number may be any length. */
#define FDIG 19

/* an incomplete number: EOF if the input ends there, even when the width
   stopped the reading (the original looks one character further) */
static int fail(struct in *in, int c)
{
    if (c == EOF && !in->eof)
        c = get(in);
    unget(in, c);
    return in->eof ? EOF : 0;
}

static int fnumber(struct in *in, int width, double *vp)
{
    char b[32];
    int c, left = width > 0 ? width : 32767, nb = 0, nd = 0, any = 0, pt = 0, xneg = 0, i;
    long e = 0, x = 0;

    c = get(in);
    if (c == '+' || c == '-') {
        if (c == '-')
            b[nb++] = '-';
        left--;
        c = left > 0 ? get(in) : EOF;
    }
    for (;;) {
        if (c >= '0' && c <= '9') {
            any = 1;
            if (nd == 0 && c == '0') {
                if (pt)
                    e--;
            } else if (nd < FDIG) {
                b[nb++] = (char)c;
                nd++;
                if (pt)
                    e--;
            } else if (!pt)
                e++;
        } else if (c == '.' && !pt)
            pt = 1;
        else
            break;
        left--;
        c = left > 0 ? get(in) : EOF;
    }
    if (!any)
        return fail(in, c);
    if (c == 'e' || c == 'E') {
        left--;
        c = left > 0 ? get(in) : EOF;
        if (c == '+' || c == '-') {
            xneg = c == '-';
            left--;
            c = left > 0 ? get(in) : EOF;
        }
        if (!(c >= '0' && c <= '9'))
            return fail(in, c);
        while (c >= '0' && c <= '9') {
            if (x < 100000L)
                x = x * 10 + (c - '0');
            left--;
            c = left > 0 ? get(in) : EOF;
        }
        e += xneg ? -x : x;
    }
    unget(in, c);
    if (nd == 0)
        b[nb++] = '0';
    b[nb++] = 'e';
    if (e < 0) {
        b[nb++] = '-';
        e = -e;
    }
    for (x = 1; x * 10 <= e; x *= 10)
        ;
    for (; x != 0; x /= 10) {
        i = (int)(e / x % 10);
        b[nb++] = (char)('0' + i);
    }
    b[nb] = '\0';
    *vp = strtod(b, (char **)0);
    return 1;
}

/* Fills set, a 256-bit map, from a scanset (after its '['): bit c is set for the
   characters that match. A ']' first, or after '^', is in the set; "a-z"
   is a range unless the '-' is first or last. Returns where the format
   goes on. */
static void add(char *set, int c)
{
    c = (unsigned char)c;
    set[c >> 3] |= (char)(1 << (c & 7));
}

#define IN(set, c) ((set)[(unsigned char)(c) >> 3] & (1 << ((c) & 7)))

static const char *scanset(const char *fmt, char *set)
{
    int i, neg = 0;

    if (*fmt == '^') {
        neg = 1;
        fmt++;
    }
    for (i = 0; i < 32; i++)
        set[i] = 0;
    if (*fmt == ']')
        add(set, *fmt++);
    while (*fmt != '\0' && *fmt != ']') {
        if (fmt[0] == '-' && fmt[-1] != '[' && fmt[-1] != '^' && fmt[1] != ']' && fmt[1] != '\0'
            && (unsigned char)fmt[-1] <= (unsigned char)fmt[1]) {
            for (i = (unsigned char)fmt[-1]; i <= (unsigned char)fmt[1]; i++)
                add(set, i);
            fmt += 2;
        } else {
            add(set, *fmt++);
        }
    }
    if (*fmt == ']')
        fmt++;
    if (neg)
        for (i = 0; i < 32; i++)
            set[i] = (char)~set[i];
    return fmt;
}

int _doscan(FILE *stream, const char *s, const char *fmt, va_list ap)
{
    struct in in;
    int count = 0, c, fc, suppress, width, len, conv, r, i, any;
    unsigned long v;
    double d;
    char *p, set[32];      /* a bit map: a frame of 255 bytes or more is
                              miscompiled (LIB-NOTES.md, compiler bugs) */

    in.f = stream;
    in.s = s;
    in.n = 0;
    in.eof = 0;
    while ((fc = (unsigned char)*fmt++) != '\0') {
        if (isspace(fc)) {
            while (isspace((unsigned char)*fmt))
                fmt++;
            do
                c = get(&in);
            while (isspace(c));
            unget(&in, c);
            continue;
        }
        if (fc != '%') {
            c = get(&in);
            if (c == EOF)
                return count != 0 ? count : EOF;
            if (c != fc) {
                unget(&in, c);
                return count;
            }
            continue;
        }
        suppress = 0;
        if (*fmt == '*') {
            suppress = 1;
            fmt++;
        }
        width = 0;
        while (*fmt >= '0' && *fmt <= '9')
            width = width * 10 + (*fmt++ - '0');
        len = 0;
        if (*fmt == 'h' || *fmt == 'l' || *fmt == 'L')
            len = *fmt++;
        conv = (unsigned char)*fmt++;
        if (conv != '[' && conv != 'c' && conv != 'n') {
            do
                c = get(&in);
            while (isspace(c));
            unget(&in, c);
        }
        switch (conv) {
        case 'd': case 'i': case 'o': case 'u': case 'x': case 'X': case 'p':
            r = integer(&in, conv == 'd' || conv == 'u' ? 10 : conv == 'i' ? 0 : conv == 'o' ? 8 : 16, width, &v);
            if (r == EOF)
                return count != 0 ? count : EOF;
            if (r == 0)
                return count;
            if (!suppress) {
                if (conv == 'p')
                    *va_arg(ap, void **) = (void *)(unsigned int)v;
                else if (len == 'l')
                    *va_arg(ap, long *) = (long)v;
                else if (len == 'h')
                    *va_arg(ap, short *) = (short)v;
                else
                    *va_arg(ap, int *) = (int)v;
                count++;
            }
            break;
        case 'e': case 'f': case 'g':  /* not E or G, as the original */
            r = fnumber(&in, width, &d);
            if (r == EOF)
                return count != 0 ? count : EOF;
            if (r == 0)
                return count;
            if (!suppress) {
                if (len == 'l' || len == 'L')
                    *va_arg(ap, double *) = d;
                else
                    *va_arg(ap, float *) = (float)d;
                count++;
            }
            break;
        case 'c':
            if (width == 0)
                width = 1;
            p = suppress ? NULL : va_arg(ap, char *);
            /* from a string, a short field stores nothing (as the original) */
            if (stream == NULL)
                for (i = 0; i < width; i++)
                    if (in.s[i] == '\0')
                        return count != 0 ? count : EOF;
            for (i = 0; i < width; i++) {
                c = get(&in);
                if (c == EOF)
                    return count != 0 ? count : EOF;
                if (p != NULL)
                    *p++ = (char)c;
            }
            if (!suppress)
                count++;
            break;
        case 's':
            p = suppress ? NULL : va_arg(ap, char *);
            c = get(&in);
            if (c == EOF)
                return count != 0 ? count : EOF;
            for (i = 0; c != EOF && !isspace(c) && (width == 0 || i < width); i++) {
                if (p != NULL)
                    *p++ = (char)c;
                c = get(&in);
            }
            unget(&in, c);
            if (p != NULL) {
                *p = '\0';
                count++;
            }
            break;
        case '[':
            fmt = scanset(fmt, set);
            p = suppress ? NULL : va_arg(ap, char *);
            any = 0;
            c = get(&in);
            if (c == EOF)
                return count != 0 ? count : EOF;
            while (c != EOF && IN(set, c) && (width == 0 || any < width)) {
                if (p != NULL)
                    *p++ = (char)c;
                any++;
                c = get(&in);
            }
            unget(&in, c);
            if (any == 0)
                return count;
            if (p != NULL) {
                *p = '\0';
                count++;
            }
            break;
        case 'n':
            if (!suppress) {
                if (len == 'l')
                    *va_arg(ap, long *) = in.n;
                else if (len == 'h')
                    *va_arg(ap, short *) = (short)in.n;
                else
                    *va_arg(ap, int *) = in.n;
            }
            break;
        case '%':
            c = get(&in);
            if (c == EOF)
                return count;   /* not EOF, as the original */
            if (c != '%') {
                unget(&in, c);
                return count;
            }
            break;
        default:
            return count != 0 ? count : EOF;
        }
    }
    return count;
}
