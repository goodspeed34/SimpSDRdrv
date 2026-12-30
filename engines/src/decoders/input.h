/* SPDX-License-Identifier: GPL-3.0-or-later */
#ifndef SKIM_INPUT_H
#define SKIM_INPUT_H
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
struct input {
	uint32_t dial, rate;
	int sign;
};
struct input decoder_input(bool iq);
void hello(const char *, const char *);
bool version_option(int, char **, const char *);
#endif
