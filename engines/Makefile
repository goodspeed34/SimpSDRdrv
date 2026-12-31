# Native entry points all live in the Rust executable. Keep each engine's
# process-local state isolated by dispatching workers through current_exe().
OUT ?= build
CPPFLAGS += -Isrc -Ivendor/vail/src -Ivendor/ft8_lib -MMD -MP
CFLAGS += -O3 -std=gnu11 -pthread
ifeq ($(WSPR_KISS),1)
CPPFLAGS += -DWSPR_KISS
else
CFLAGS += $(shell pkg-config --cflags fftw3f)
endif
C_FILES = $(filter-out vendor/wsprd/metric_tables.c,$(wildcard vendor/vail/src/*.c vendor/ft8_lib/*/*.c vendor/wsprd/*.c)) src/decoders/input.c src/decoders/audio.c
OBJECTS = $(addprefix $(OUT)/,$(C_FILES:.c=.o) cw.o ft8.o ft4.o wspr.o)

$(OUT)/libdecoders.a: $(OBJECTS) Makefile
	$(AR) rcs $@ $(OBJECTS)
.PHONY: libs
libs:
	@pkg-config --libs fftw3f
	@echo -lm -pthread
$(OUT)/%.o: %.c Makefile
	@mkdir -p "$(@D)"
	$(CC) $(CPPFLAGS) $(CFLAGS) -c $< -o $@
$(OUT)/cw.o: src/decoders/morse.c
$(OUT)/wspr.o: src/decoders/wspr.c
$(OUT)/ft8.o $(OUT)/ft4.o: src/decoders/ftx.c
$(OUT)/cw.o $(OUT)/wspr.o $(OUT)/ft8.o $(OUT)/ft4.o: Makefile
	$(CC) $(CPPFLAGS) $(CFLAGS) -Dmain=simpsdr_$(@F:.o=) -DFT4_MODE=$(if $(filter ft4.o,$(@F)),1,0) -c $(filter %.c,$^) -o $@
-include $(OBJECTS:.o=.d)
