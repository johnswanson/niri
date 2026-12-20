precision highp float;

#if defined(DEBUG_FLAGS)
uniform float niri_tint;
#endif

// In buffer pixels of the textures.
varying vec2 niri_v_coords;
uniform float niri_scale;
uniform float niri_alpha;

uniform sampler2D niri_tex_sharp;
uniform sampler2D niri_tex_blurred;
// Size of both textures in buffer pixels.
uniform vec2 tex_size;

// Maps texture coordinates (0 to 1 over the whole texture) to the clip geometry (0 to 1), and
// back. The clip geometry is the rounded rectangle of the glass.
uniform mat3 input_to_geo;
uniform mat3 geo_to_input;
uniform vec2 geo_size;
uniform vec4 corner_radius;

// Lengths are in the units of geo_size.
uniform float refraction;
uniform float edge_width;
uniform float rim_width;
uniform float chromatic_aberration;
uniform float rim;
uniform float frost;
uniform float tint;
// Unit vector toward the light, y down.
uniform vec2 light_dir;

float niri_rounding_alpha(vec2 coords, vec2 size, vec4 corner_radius);
vec4 postprocess(vec4 color);

// Signed distance from the edge of the rounded rectangle, negative inside.
float sdf(vec2 p) {
    vec2 half_size = geo_size * 0.5;
    vec2 c = p - half_size;
    float r;
    if (c.x < 0.0) {
        r = c.y < 0.0 ? corner_radius.x : corner_radius.w;
    } else {
        r = c.y < 0.0 ? corner_radius.y : corner_radius.z;
    }
    vec2 q = abs(c) - half_size + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

// The backdrop at a point of the clip geometry, frosted. Points outside the textures clamp to
// their edge.
vec4 backdrop(vec2 p) {
    vec2 uv = (geo_to_input * vec3(p / geo_size, 1.0)).xy;
    vec2 half_texel = 0.5 / tex_size;
    uv = clamp(uv, half_texel, 1.0 - half_texel);
    return mix(texture2D(niri_tex_sharp, uv), texture2D(niri_tex_blurred, uv), frost);
}

void main() {
    vec2 uv = niri_v_coords / tex_size;
    vec3 coords_geo = input_to_geo * vec3(uv, 1.0);
    vec2 p = coords_geo.xy * geo_size;

    // Distance inside the edge, and the outward normal of the edge.
    float e = max(-sdf(p), 0.0);
    vec2 g = vec2(sdf(p + vec2(1.0, 0.0)) - sdf(p - vec2(1.0, 0.0)),
                  sdf(p + vec2(0.0, 1.0)) - sdf(p - vec2(0.0, 1.0)));
    g = length(g) > 0.0 ? normalize(g) : vec2(0.0);

    // 1 at the edge, 0 past the band.
    float t = edge_width > 0.0 ? clamp(1.0 - e / edge_width, 0.0, 1.0) : 0.0;
    // Sample further out near the edge, so that what lies beyond the edge bends in.
    float bend = refraction * t * t;
    vec2 q = p + g * bend;
    // Red out, blue in.
    vec2 dc = g * bend * chromatic_aberration * 0.5;
    vec4 mid = backdrop(q);
    vec4 color = vec4(backdrop(q + dc).r, mid.g, backdrop(q - dc).b, mid.a);

    color = postprocess(color);

    // Colors are premultiplied, so white is the alpha.
    color.rgb = mix(color.rgb, vec3(color.a), tint);

    // Lit on the edges that face the light and on the edges opposite them.
    float spec = pow(abs(dot(g, light_dir)), 3.0);
    float line = 1.0 - smoothstep(0.0, rim_width, e);
    color.rgb += rim * (line * 0.85 + 0.12 * t) * (0.2 + 0.8 * spec) * color.a;
    color.rgb = min(color.rgb, vec3(color.a));

    if (coords_geo.x < 0.0 || 1.0 < coords_geo.x || coords_geo.y < 0.0 || 1.0 < coords_geo.y) {
        // Clip outside geometry.
        color = vec4(0.0);
    } else {
        // Apply corner rounding inside geometry.
        color = color * niri_rounding_alpha(p, geo_size, corner_radius);
    }

    color = color * niri_alpha;

#if defined(DEBUG_FLAGS)
    if (niri_tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif

    gl_FragColor = color;
}
