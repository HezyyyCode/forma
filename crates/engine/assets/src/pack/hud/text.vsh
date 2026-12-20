#version 330
#extension GL_ARB_separate_shader_objects : require
#include <minecraft:dynamictransforms.glsl>
#include <minecraft:projection.glsl>
#include <forma:canvas.glsl>

layout(location=0) in vec3 Position;
layout(location=1) in vec4 Color;
layout(location=2) in vec2 UV0;
#ifdef AFFECTED_BY_FOG_AND_LIGHT
#include <minecraft:fog.glsl>
#include <minecraft:sample_lightmap.glsl>
layout(location=3) in ivec2 UV2;
uniform sampler2D Sampler2;
layout(location=0) out float sphere;
layout(location=1) out float cylinder;
#endif
layout(location=2) out vec4 ink;
layout(location=3) out vec2 uv;
layout(location=4) flat out int layer;
layout(location=5) out vec4 distances;

void main() {
    vec4 view = ModelViewMat * vec4(Position, 1.0);
    gl_Position = ProjMat * view;
    uv = UV0;
    ink = Color;
    layer = 0;
    distances = vec4(0.0);
#ifdef AFFECTED_BY_FOG_AND_LIGHT
    sphere = fog_spherical_distance(Position);
    cylinder = fog_cylindrical_distance(Position);
    ink *= sample_lightmap(Sampler2, UV2);
#else
    if (abs(ProjMat[3][3] - 1.0) > 0.001) return;
    vec2 unit = vec2(ProjMat[0][0], ProjMat[1][1]);
    vec2 pixel = gl_Position.xy / unit;
    if (abs(pixel.x) > 32768.0) {
        vec2 pos;
        int anchor;
        ivec2 mapping = ivec2(0);

        if (pixel.y >= formaTag * 4.0 - 2.0) {
            // Keep encoded bitmap columns in GUI space. Projecting a large
            // pen and dividing back can shift adjacent edges by a full pixel.
            pixel.x = view.x - floor(-ProjMat[3].x / unit.x + 0.001);
            vec2 coord = round(pixel * 0.25);
            float row = floor(coord.x / formaStride);
            anchor = formaAnchor(row, ink);
            if (anchor < 0) return;
            if (coord.y >= formaValueTag) {
                coord = 2.0 * round(pixel * 0.125);
                vec4 box;
                vec3 params;
                if (!formaValue(int((coord.y - formaValueTag) * 0.25), box, ink, params)) return;
                int bits = formaBits(Color.rgb);
                int segment = int(-row - 9.0) * 512 + int(mod(coord.x, formaStride) * 0.25);
                float dt = mod(GameTime * 24000.0 - float(segment >> 4), 24000.0);
                if (dt > 23996.0) dt = 0.0;
                float t = clamp(dt / float((segment & 15) + 1), 0.0, 1.0);
                float value = mix(float(bits >> 12), float(bits & 4095), t) / 4095.0;
                int kind = int(params.x);
                if (kind <= 1) {
                    if (kind == 1) box.x += box.z * (1.0 - value);
                    box.z *= value;
                } else if (kind == 2) {
                    box.y += box.w * (1.0 - value);
                    box.w *= value;
                } else if (kind == 4) ink.a *= value;
                else if (kind == 5) box.xy += params.yz * value;
                vec2 corner = mod(coord * 0.5, 2.0);
                pos = box.xy + corner * box.zw;
                distances = vec4((corner - 0.5) * box.zw, box.zw * 0.5);
                uv = vec2(kind <= 1 || kind == 3 ? params.y : 0.0, value);
                layer = kind == 3 ? 6 : 5;
            } else {
                float band = floor((coord.y - formaTag) / formaBand);
                vec4 modulation;
                vec4 clip = formaMaterial(int(band), modulation, mapping);
                if (clip.z <= clip.x) return;
                pos = vec2(mod(coord.x, formaStride), coord.y - formaTag - band * formaBand - row) - formaOrigin;
                if (mapping.y == 1) {
                    // A two-pixel quad starts at 3 * alpha in logical pen space.
                    ink.a *= floor(pos.x / 3.0) / 255.0;
                    pos = vec2(mod(pos.x, 3.0), pos.y) * 0.5 * formaSize;
                }
                distances = vec4(pos - clip.xy, clip.zw - pos);
                ink *= modulation;
                if (mapping.x == 2) {
                    // Only decorative ink expands. Keep clipping in logical space.
                    gl_Position.xy = (pos / formaSize - 0.5) * vec2(2.0, -2.0);
                    layer = 1;
                    return;
                }
            }
        } else {
            vec2 coord = pixel * 0.25;
            // Use the same rounded GUI coordinate for both halves of the quad address.
            float guiX = view.x - floor(-ProjMat[3].x / unit.x + 0.001);
            float address = round(guiX * 0.25);
            int col = int(mod(address, formaStride)) - 1536;
            float row = floor((col >= 0 ? address : coord.x) / formaStride);
            anchor = formaAnchor(row, ink);
            if (anchor < 0) return;
            int packedRow = int(-row) - 32;
            if (col >= 0 && packedRow >= 0 && packedRow < 768) {
                int bits = formaBits(Color.rgb);
                int data = ((packedRow & 255) << 12) | ((col / 16 * 8 + (col & 7)) << 4) | (bits >> 20);
                vec2 origin = vec2(bits & 1023, (bits >> 10) & 1023);
                vec2 corner = vec2(float((col >> 3) & 1), step(-7.0, coord.y));
                ink.rgb = vec3(1.0);
                distances = vec4(1.0);
                if (packedRow < 256 && (data >> 10) >= 768) {
                    pos = origin + corner * vec2((data & 63) + 1, ((data >> 6) & 63) + 1);
                    ink.a *= float((data >> 12) & 63) / 63.0;
                } else if (packedRow < 256 && (data >> 10) >= 640) {
                    vec2 size;
                    vec4 clip = formaObject((data >> 12) & 31, size);
                    float angle = float((data >> 6) & 63) * 0.09817477042;
                    float c = cos(angle), s = sin(angle);
                    pos = origin - vec2(64.0,484.0) + 0.5 * size + mat2(c,s,-s,c) * ((corner - 0.5) * size);
                    if (angle == 0.0) distances = vec4(pos - clip.xy, clip.zw - pos);
                    ink.a *= float(data & 63) / 63.0;
                } else if (packedRow < 256) {
                    pos = origin + corner * vec2(data & 1023, data >> 10);
                } else if (packedRow < 512) {
                    float side = float(data & 255);
                    float angle = float((data >> 8) & 63) * 0.09817477042;
                    float c = cos(angle), s = sin(angle);
                    pos = origin + 0.5 * side + mat2(c,s,-s,c) * ((corner - 0.5) * side);
                    ink.a *= float(data >> 14) / 63.0;
                } else {
                    float side = float(data & 511);
                    float cut = float((data >> 9) & 511);
                    int edge = data >> 18;
                    pos = origin + corner * side;
                    if (edge == 0) pos.x -= cut;
                    if (edge == 1) pos.y -= cut;
                    distances = vec4(corner,1.0-corner) * side;
                    distances[edge] -= cut;
                }
            } else {
                pos = vec2(mod(coord.x, formaStride), coord.y + 10.0 - row) - formaOrigin;
                distances = vec4(1.0);
            }
        }
        const vec2 edges[9] = vec2[9](vec2(0), vec2(-1,1), vec2(1,1), vec2(-1,-1),
            vec2(1,-1), vec2(0,1), vec2(0,-1), vec2(-1,0), vec2(1,0));
        vec2 scale = ScreenSize / formaSize;
        float factor = mapping.x == 1 ? max(scale.x, scale.y) : min(scale.x, scale.y);
        vec2 slack = vec2(1.0) - factor / scale;
        gl_Position.xy = (pos - 0.5 * formaSize) * factor * vec2(2.0,-2.0) / ScreenSize + edges[anchor] * slack;
        if (layer == 0) layer = 1;
    } else if (pixel.x >= -8194.0 && pixel.x <= -8174.0) {
        int bits = formaBits(Color.rgb);
        vec2 pin = vec2(bits & 1023, (bits >> 10) & 1023);
        vec2 corner = step(vec2(-8184.0, 18.0), pixel);
        if ((bits & 0x800000) != 0) {
            layer = 4;
            int pixelIndex = bits & 0x1fffff;
            int rowWidth = int(formaSize.x) * 2;
            pin = (vec2(pixelIndex % rowWidth, pixelIndex / rowWidth) + 0.5) * 0.5;
            float size = formaCursorSide * (1.0 + 0.5 * float((bits >> 21) & 3));
            gl_Position.xy = formaClip(pin + (corner - 0.5) * size);
            return;
        }
        vec2 flip = vec2((bits >> 20) & 1, (bits >> 21) & 1);
        layer = 2 + ((bits >> 22) & 1);
        uv = 1.0 - abs(corner - flip);
        gl_Position.xy = formaClip(pin + (corner - flip) * 12.0 + (flip - 0.5) * (layer == 3 ? -2.0 : 5.0));
    }
#endif
}
