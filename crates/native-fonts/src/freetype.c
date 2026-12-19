// Isolate the native font parser from the Rust importer. Input is one local
// font and a pixel size. Output is a sequence of (scalar, 26.6 advance) pairs.
#include <ft2build.h>
#include FT_FREETYPE_H
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    FT_Library library;
    FT_Face face;
    if (argc != 3 || FT_Init_FreeType(&library)) return 1;
    FT_UInt size = (FT_UInt)strtoul(argv[2], NULL, 10);
    if (!size || size > 4096 || FT_New_Face(library, argv[1], 0, &face) ||
        FT_Select_Charmap(face, FT_ENCODING_UNICODE) ||
        FT_Set_Pixel_Sizes(face, size, size)) return 2;

    FT_UInt glyph;
    FT_ULong cp = FT_Get_First_Char(face, &glyph);
    while (glyph && cp <= 0x10ffff) {
        // The Java 26.4 client requests outline metrics without an embedded bitmap.
        if (FT_Load_Glyph(face, glyph, FT_LOAD_NO_BITMAP | FT_LOAD_BITMAP_METRICS_ONLY)) return 3;
        if (printf("%lu %ld\n", cp, face->glyph->advance.x) < 0) return 4;
        cp = FT_Get_Next_Char(face, cp, &glyph);
    }
    FT_Done_Face(face);
    FT_Done_FreeType(library);
    return fflush(stdout) != 0;
}
