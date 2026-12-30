/* SPDX-License-Identifier: GPL-3.0-or-later */
#ifndef SKIM_AUDIO_H
#define SKIM_AUDIO_H
#include <stdint.h>
#include <stddef.h>
void report_audio(double, double, double, const char *, double);
int audio_slots(int, char **, const char *, const char *, size_t,
		void (*)(const int16_t *));
void wspr_decode(const int16_t *);
#endif
