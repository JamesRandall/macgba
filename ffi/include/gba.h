// The emulator core (Rust) as C: see ffi/src/lib.rs.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/// A console with a cartridge in, its debugger and rewind. Use it from one thread at a time.
typedef struct GbaSession GbaSession;

#define GBA_SOUND_RATE 65536
#define GBA_THUMB_WIDTH 90
#define GBA_THUMB_HEIGHT 60

/// From JSON: {"path": a ROM or a program's source}, and if they're wanted "bios": a file with a console's own,
/// "opening": whether to see its opening, and "time": what a cartridge's clock says, in seconds since 1970 where the user is.
/// NULL if it can't, with why in `error` (free it with gba_string_free).
GbaSession *gba_new(const char *description, char **error);
void gba_free(GbaSession *s);
void gba_string_free(char *s);
void gba_bytes_free(uint8_t *p, size_t length);

/// Runs for at most `clocks`: 0 it did, 1 a frame ended, 2 the debugger stopped it.
int32_t gba_run(GbaSession *s, uint64_t clocks);
uint64_t gba_now(const GbaSession *s);
/// Its clocks, a second.
double gba_hz(const GbaSession *s);
double gba_refresh_rate(const GbaSession *s);
/// Whether the program's gone wrong: there's no instruction where it is.
bool gba_crashed(const GbaSession *s);
/// The last whole frame, RGBA, until it next runs: 240 x 160.
const uint32_t *gba_frame(const GbaSession *s, uint32_t *width, uint32_t *height, uint64_t *number);
/// Video memory as a picture, RGBA: "tiles", "map", "sprites", "sprite", "palette" or "screen". Free it with gba_bytes_free. NULL if there isn't one.
uint8_t *gba_picture(const GbaSession *s, const char *what, const char *arguments, uint32_t *width, uint32_t *height, size_t *length);
/// Takes the sound made since last time: GBA_SOUND_RATE a second, left and right. Says how many numbers.
size_t gba_audio(GbaSession *s, int16_t *out, size_t max);

/// The buttons that are down, a bit each: A, B, SELECT, START, right, left, up, down, R, L.
void gba_input(GbaSession *s, uint16_t buttons);

/// Everything else, as JSON: {"ok": …} or {"error": "…"}. With no session, the few that don't need one.
char *gba_command(GbaSession *s, const char *name, const char *arguments);
void gba_peek(const GbaSession *s, uint32_t address, uint8_t *out, size_t length);
bool gba_poke(GbaSession *s, uint32_t address, const uint8_t *data, size_t length);

/// Free it with gba_bytes_free.
uint8_t *gba_save_state(GbaSession *s, size_t *length);
/// NULL if it worked, or why it didn't.
char *gba_load_state(GbaSession *s, const uint8_t *data, size_t length);

/// The cartridge's own memory. Free it with gba_bytes_free.
uint8_t *gba_ram(const GbaSession *s, size_t *length);
bool gba_load_ram(GbaSession *s, const uint8_t *data, size_t length);

/// A small picture of a moment there is to go back to, and when it was.
uint64_t gba_thumbnail(const GbaSession *s, size_t index, uint32_t *out);
