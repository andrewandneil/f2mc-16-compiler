/* stddef.h: common definitions (C90 7.1.6).
 * Part of the f2mc-16-compiler runtime library. SPDX-License-Identifier: MIT */

#ifndef __STDDEF_H__
#define __STDDEF_H__

#if !defined(_STDDEF_)
#define _STDDEF_

typedef long ptrdiff_t;

#define NULL ((void*)0)
typedef unsigned int size_t;

#define offsetof(type,member) ((size_t)(&((type*)0)->member))
#endif

#endif /* __STDDEF_H__ */
