/* _doscan: the scanning engine of the scanf family (C90 7.9.6.2).
 * SPDX-License-Identifier: MIT
 *
 * Input comes from a stream, or from a string when stream is NULL.
 * Integers are taken modulo 2^32 and stored truncated to the argument's
 * size; %x, %o and %u accept a sign; "0x" with no hex digit after it is
 * a matching failure. A conversion that is not known ends the scan as an
 * input failure would. These follow the original library
 * (asm/LIB-NOTES.md, "scanf"). Floating-point conversions are not done
 * yet. */
#include <ctype.h>
#include <stdarg.h>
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
        c = *in->s != '\0' ? (unsigned char)*in->s : EOF;
    if (in->f == NULL && c != EOF)
        in->s = in->s + 1;              /* fcc907 miscompiles *p->m++ with far data (LIB-NOTES.md) */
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
