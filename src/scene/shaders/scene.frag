#version 100

precision mediump float;

varying vec4 v_color;

// 1 minus the dimming.
uniform float brightness;

// Vertex colors are linear, and the target holds sRGB.
vec3 srgb_from_linear(vec3 linear) {
    vec3 low = linear * 12.92;
    vec3 high = 1.055 * pow(linear, vec3(1.0 / 2.4)) - 0.055;
    return mix(low, high, step(0.0031308, linear));
}

void main() {
    vec3 linear = clamp(v_color.rgb, 0.0, 1.0);
    gl_FragColor = vec4(srgb_from_linear(linear) * brightness, 1.0);
}
