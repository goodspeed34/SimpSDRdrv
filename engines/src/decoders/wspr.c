/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "audio.h"
int
main(int argc, char **argv)
{
	return audio_slots(argc, argv, "wsprdec", "WSPR", 120 * 12000,
			   wspr_decode);
}
