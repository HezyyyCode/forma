#version 300 es
precision highp float;
in vec2 texCoord;
out vec4 fragColor;
uniform vec2 OutSize;
uniform float Time;
uniform int Mode;
uniform bool DepthOnly;
uniform vec3 Top;
uniform vec3 Bottom;
uniform float Cell;

void main() {
    vec2 p = vec2(texCoord.x, 1.0 - texCoord.y);
    vec3 color = mix(Top, Bottom, p.y);
    float depth = 0.0;
    if (Mode == 1) {
        vec2 tile = floor(p * OutSize / Cell);
        color = mix(Top, Bottom, mod(tile.x + tile.y, 2.0));
    }
    if (Mode == 2) {
        // Moving layers provide known depth breaks for focus and temporal tests.
        float aspect = OutSize.x / OutSize.y;
        vec2 sun = (p - vec2(0.7 + 0.09 * sin(Time * 0.22), 0.31)) * vec2(aspect, 1.0);
        color += vec3(0.65, 0.35, 0.13) * exp(-8.0 * length(sun));
        color = mix(color, vec3(1.0, 0.94, 0.78), 1.0 - smoothstep(0.073, 0.075, length(sun)));
        for (int i = 0; i < 3; i++) {
            float k = float(i);
            float x = p.x * aspect + Time * (0.012 + 0.016 * k);
            float ridge = 0.49 + k * 0.17 + 0.085 * sin(x * 5.0 + k) + 0.054 * sin(x * 11.0 + 3.0 * k) + 0.023 * cos(x * 31.0 + k);
            float d = p.y - ridge;
            float aa = max(fwidth(d) * 0.5, 0.00001);
            if (d > 0.0) depth = 0.16 + k * 0.34;
            vec3 layer = mix(vec3(0.42, 0.37, 0.54), vec3(0.06, 0.11, 0.20), k * 0.5);
            layer += 0.07 * (1.0 - smoothstep(0.0, 0.21, d));
            color = mix(color, layer, smoothstep(-aa, aa, d));
        }
    }
    fragColor = DepthOnly ? vec4(depth, 0.0, 0.0, 1.0) : vec4(color, 1.0);
}
