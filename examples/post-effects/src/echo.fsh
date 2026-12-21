vec4 shade(vec2 uv) {
    vec2 offset = vec2(0.006 + 0.002 * sin(Time * 1.4), 0.001);
    vec4 previous = texture(PreviousSampler, uv - offset);
    vec3 world = texture(WorldSampler, uv).rgb;
    return vec4(mix(world, previous.rgb, previous.a * 0.86), 1.0);
}
