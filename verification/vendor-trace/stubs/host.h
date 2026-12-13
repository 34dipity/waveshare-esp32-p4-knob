#pragma once

#include <stddef.h>
#include <stdint.h>
#include <sys/cdefs.h>

#ifndef __containerof
#define __containerof(pointer, type, member) ((type *)((char *)(pointer) - offsetof(type, member)))
#endif
