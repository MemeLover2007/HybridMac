#pragma once
// macOS has more than one kind of MetalFX's temporal scaler. It picks one by the chip, the number of its GPU cores and the size of the picture, and says nowhere which it took. The name of the class of
// the scaler that was made tells. Two are in use; read in MetalFX of macOS 27.2:
//   V4    an M1 to M4, and an M5 or later with fewer than 20 GPU cores; with 20 where the picture has more than 4,096,000 points
//   BBR   an M5 or later with more than 20 GPU cores; with 20 up to that size. It has another network, and a part of that runs beside the picture, as an order on an older queue of its own
// All that was measured here was measured with the first. What rests on that asks first, and any other kind, also one nobody has heard of, counts as not tried.
#include <string.h>
static int mfx_kind_tried(const char *kind)
{
    const size_t n = kind ? strlen(kind) : 0;
    return n >= 2 && !strcmp(kind + n - 2, "V4");
}
