// Nearer samples have a higher raw reversed depth.
vec4 shade(vec2 uv) {
    float focus = smoothstep(0.08, 0.65, texture(ZSampler, uv).r);
    return mix(texture(SoftSampler, uv), texture(WorldSampler, uv), focus);
}
