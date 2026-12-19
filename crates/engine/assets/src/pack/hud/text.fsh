#version 330
#extension GL_ARB_separate_shader_objects : require
#include <minecraft:dynamictransforms.glsl>
#include <minecraft:oit.glsl>
#ifdef AFFECTED_BY_FOG_AND_LIGHT
#include <minecraft:fog.glsl>
layout(location=0) in float sphere;
layout(location=1) in float cylinder;
#endif
uniform sampler2D Sampler0;
#include <forma:vector.glsl>
layout(location=2) in vec4 ink;
layout(location=3) in vec2 uv;
layout(location=4) flat in int layer;
layout(location=5) in vec4 distances;
#ifndef OIT_ALPHA_ONLY
layout(location=0) out vec4 fragColor;
#endif

void main() {
    if (layer == 1 && any(lessThan(distances, vec4(0.0)))) discard;
    vec4 result;
    if (layer >= 5) {
        float radius = min(distances.z, distances.w);
        float sd;
        if (layer == 6) {
            float angle = mod(atan(distances.x, -distances.y), 6.2831853);
            if (uv.y <= 0.0 || angle > uv.y * 6.2831853) discard;
            sd = abs(length(distances.xy) - max(0.0, radius - 0.6 * uv.x)) - uv.x * 0.5;
        } else {
            float r = min(uv.x, radius);
            vec2 q = abs(distances.xy) - distances.zw + r;
            sd = length(max(q, vec2(0.0))) + min(max(q.x,q.y),0.0) - r;
        }
        float aa = max(0.5 * fwidth(sd), 0.0001);
        result = ink * ColorModulator;
        result.a *= 1.0 - smoothstep(-aa, aa, sd);
    } else if (layer == 4) {
        result = texture(Sampler0, uv);
    } else if (layer >= 2) {
        float edge = length(max(uv - vec2(0.32), 0.0)) - 0.54;
        float fade = 1.0 - smoothstep(0.10, 0.20, abs(edge));
        vec3 glow = layer == 3 ? vec3(1.0) : vec3(0.46, 1.0, 0.90);
        result = vec4(mix(vec3(0.04, 0.15, 0.21), glow, 1.0 - smoothstep(0.05, 0.11, abs(edge))), fade);
    } else {
        vec4 sampleInk = texture(Sampler0, uv);
#ifdef IS_GRAYSCALE
        result = sampleInk.rrrr * ink * ColorModulator;
#else
        ivec2 texDim = textureSize(Sampler0, 0);
        ivec2 texCoord = clamp(ivec2(uv * vec2(texDim)), ivec2(0), texDim - ivec2(1));
        vec4 carrierSample = texelFetch(Sampler0, texCoord, 0);
        int tmpl;
        float op;
        if (formaIsCarrier(carrierSample, tmpl, op)) {
            float sd = formaHalfPlane(tmpl, formaCarrierLocal(uv));
            float feather = max(0.5 * fwidth(sd), 1e-4);
            float cov = 1.0 - smoothstep(-feather, feather, sd);
            result = vec4(ink.rgb * ColorModulator.rgb, cov * op * ink.a * ColorModulator.a);
        } else {
            result = sampleInk * ink * ColorModulator;
        }
#endif
    }
    if (result.a < (layer == 0 ? 0.1 : 0.005)) discard;
#ifdef OIT_ALPHA_ONLY
    executeAlphaOnlyPhase(gl_FragCoord.z, result.a);
#else
#ifdef AFFECTED_BY_FOG_AND_LIGHT
    result = apply_fog(result, sphere, cylinder, FogEnvironmentalStart, FogEnvironmentalEnd, FogRenderDistanceStart, FogRenderDistanceEnd, FogColor);
#endif
#ifdef OIT_ACCUMULATE
    result = sampleColorForAccumulation(result);
#endif
    fragColor = result;
#endif
}
