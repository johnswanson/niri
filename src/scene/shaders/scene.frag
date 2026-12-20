#version 100

//_DEFINES_

// A texture that repeats many times over a mesh needs the precision.
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif

// The base color texture, or one white pixel for a mesh that has none.
uniform sampler2D tex;
// 1.0 when sampling gives the sRGB values that the texture stores, and 0.0 when the GL has
// already converted them to linear.
uniform float tex_is_srgb;

// 1 minus the dimming.
uniform float brightness;

#if defined(FOG)
// The linear color of the fog.
uniform vec3 fog_color;
#endif

varying vec4 v_color;
varying vec2 v_tex_coord;
#if defined(FOG)
// On a GPU without highp in fragment shaders, length() can lose a component of this below about
// 1/128 and overflow above about 128, which gives slightly too little fog or full fog there.
varying vec3 v_fog;
#endif

// Vertex colors are linear, and the target holds sRGB.
vec3 srgb_from_linear(vec3 linear) {
    vec3 low = linear * 12.92;
    vec3 high = 1.055 * pow(linear, vec3(1.0 / 2.4)) - 0.055;
    return mix(low, high, step(0.0031308, linear));
}

vec3 linear_from_srgb(vec3 srgb) {
    vec3 low = srgb / 12.92;
    vec3 high = pow((srgb + 0.055) / 1.055, vec3(2.4));
    return mix(low, high, step(0.04045, srgb));
}

void main() {
    vec3 base = texture2D(tex, v_tex_coord).rgb;
    base = mix(base, linear_from_srgb(base), tex_is_srgb);

    vec3 linear = clamp(base * v_color.rgb, 0.0, 1.0);
#if defined(FOG)
    // exp(...) is the share of its own color that the fog leaves the surface.
    linear = mix(fog_color, linear, exp(-length(v_fog)));
#endif
    gl_FragColor = vec4(srgb_from_linear(linear) * brightness, 1.0);
}
