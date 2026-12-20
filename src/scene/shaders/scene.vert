#version 100

// The fog is compiled in only with FOG, so that a Scene without fog is drawn by a program that
// has none of it.
//_DEFINES_

uniform mat4 clip_from_world;
#if defined(FOG)
uniform vec3 camera_position;
uniform float fog_density;
#endif

attribute vec3 position;
attribute vec4 color;
attribute vec2 tex_coord;

varying vec4 v_color;
varying vec2 v_tex_coord;
#if defined(FOG)
// The vector from the camera to the surface, times the density of the fog. Its length at a
// fragment is how much fog lies between the two.
varying vec3 v_fog;
#endif

void main() {
    v_color = color;
    v_tex_coord = tex_coord;
#if defined(FOG)
    v_fog = (position - camera_position) * fog_density;
#endif
    gl_Position = clip_from_world * vec4(position, 1.0);
}
