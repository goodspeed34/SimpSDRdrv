# Native entry points all live in the Rust executable. Keep each engine's
# process-local state isolated by dispatching workers through current_exe().
OUT ?= build
PKGS = cairo portaudio-2.0 fftw3f
MS = vendor/morse
MD = $(MS)/libmorsedec
WX_CONFIG ?= wx-config
ifeq ($(OS),Windows_NT)
  PLATFORM = radio
  EXTRA = -lopengl32 -lws2_32 -lwinhttp -lole32 -loleaut32 -luuid -lwinmm
else
  PLATFORM = radio_posix
  PKGS += libcurl
  ifeq ($(shell uname),Darwin)
    EXTRA = -framework OpenGL -lobjc
  else
    PKGS += gl libpulse
    PLATFORM += desktop_audio_pulse
  endif
endif
CXXFLAGS += -O2 -std=c++17 -pthread $(shell $(WX_CONFIG) --cxxflags) $(shell pkg-config --cflags $(PKGS))
CPPFLAGS += -I$(OUT) -Isrc -Ivendor/vail/src -Ivendor/ft8_lib -I$(MD)/include -I$(MD)/third_party/simde -DMORSEDEC_STATIC -MMD -MP
CFLAGS += -O3 -std=gnu11 -pthread $(shell pkg-config --cflags fftw3f)
MS_FILES = wx_main cairo_display gl_waterfall stats stats_ui profiles profile_ui settings settings_ui network sdr_console receiver morsedec_decoder vail_decoder bandmap_labels desktop_audio tci spy_server $(PLATFORM)
C_FILES = $(filter-out vendor/wsprd/metric_tables.c,$(wildcard vendor/vail/src/*.c vendor/ft8_lib/*/*.c vendor/wsprd/*.c $(MD)/src/*.c)) src/decoders/input.c src/decoders/audio.c
OBJECTS = $(addprefix $(OUT)/,$(C_FILES:.c=.o) $(addprefix $(MS)/src/,$(addsuffix .o,$(MS_FILES))) cw.o ft8.o ft4.o wspr.o)

$(OUT)/libengines.a: $(OBJECTS) Makefile
	$(AR) rcs $@ $(OBJECTS)
.PHONY: libs
libs:
	@$(WX_CONFIG) --libs gl,core,net,xml,base
	@pkg-config --libs $(PKGS)
	@echo $(EXTRA)
$(OUT)/%.o: %.cpp Makefile
	@mkdir -p "$(@D)"
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -c $< -o $@
$(OUT)/%.o: %.c Makefile
	@mkdir -p "$(@D)"
	$(CC) $(CPPFLAGS) $(CFLAGS) -c $< -o $@
$(OUT)/cw.o: src/decoders/morse.c
$(OUT)/wspr.o: src/decoders/wspr.c
$(OUT)/ft8.o $(OUT)/ft4.o: src/decoders/ftx.c
$(OUT)/cw.o $(OUT)/wspr.o $(OUT)/ft8.o $(OUT)/ft4.o: Makefile
	$(CC) $(CPPFLAGS) $(CFLAGS) -Dmain=simpsdr_$(@F:.o=) -DFT4_MODE=$(if $(filter ft4.o,$(@F)),1,0) -c $(filter %.c,$^) -o $@
-include $(OBJECTS:.o=.d)
$(OUT)/vendor/morse/src/wx_main.o: $(OUT)/zh.inc
$(OUT)/zh.inc: $(MS)/zh_CN.po
	msgfmt $< -o $(OUT)/zh.mo
	od -An -v -tu1 $(OUT)/zh.mo | awk '{for(i=1;i<=NF;i++)printf "%s,",$$i; print ""}' > $@
