#include <minecraft:globals.glsl>

const float formaCursorSide = @CURSOR_SIDE@.0;
const vec2 formaSize = vec2(@WIDTH@.0, @HEIGHT@.0);
const float formaStride = @STRIDE@.0;
const vec2 formaOrigin = vec2(@ORIGIN_X@.0, @ORIGIN_Y@.0);
const float formaTag = @TAG@.0;
const float formaBand = @BAND@.0;

int formaAnchor(inout float row, inout vec4 tint) {
    const float rows = @ROWS@.0;
    const float gap = @GAP@.0;
    bool positive = row > 0.0;
    float bank = positive ? ceil((row + 9.0 - gap) / rows) : floor((-row - 9.0) / rows);
    row += positive ? -(bank * rows + gap) : bank * rows;
    if (row > -9.0 || row < -formaOrigin.y - formaSize.y + 1.0) return -1;
    if (positive && bank == 5.0) {
        ivec3 rgb = ivec3(round(tint.rgb * 255.0));
        ivec3 bits = rgb & ivec3(1);
        int level = 1 + 4 * bits.r + 2 * bits.g + bits.b;
        tint.rgb = vec3(rgb - bits) / 254.0;
        tint.a *= float(level) / 9.0;
        return 0;
    }
    if (bank > 4.0) return -1;
    return int(bank) + (positive ? 4 : 0);
}

vec4 formaMaterial(int index, out vec4 modulation, out ivec2 mapping) {
    mapping = ivec2(0);
    modulation = vec4(1.0);
    switch (index) {
        @CASES@
        default: return vec4(0.0);
    }
}

vec2 formaClip(vec2 point) {
    vec2 scale = ScreenSize / formaSize;
    return (point - 0.5 * formaSize) * min(scale.x, scale.y) * vec2(2.0, -2.0) / ScreenSize;
}

int formaBits(vec3 tint) {
    ivec3 channels = ivec3(round(tint * 255.0));
    return (channels.r << 16) | (channels.g << 8) | channels.b;
}

const float formaValueTag = @VALUE_TAG@.0;

bool formaValue(int id, out vec4 box, out vec4 ink, out vec3 params) {
    switch (id) {
        @TEMPLATES@
        default: return false;
    }
    return true;
}

vec4 formaObject(int id, out vec2 size) {
    size = vec2(0.0);
    switch (id) {
        @WINDOWS@
        default: return vec4(0.0);
    }
}
