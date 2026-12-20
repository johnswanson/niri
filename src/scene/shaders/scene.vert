#version 100

uniform mat4 clip_from_world;
uniform vec3 camera_position;
// 0.0 without fog.
uniform float fog_density;

attribute vec3 position;
attribute vec4 color;
attribute vec2 tex_coord;

varying vec4 v_color;
varying vec2 v_tex_coord;
// The vector from the camera to the surface, times the density of the fog. Its length at a
// fragment is how much fog lies between the two.
varying vec3 v_fog;

void main() {
    v_color = color;
    v_tex_coord = tex_coord;
    v_fog = (position - camera_position) * fog_density;
    gl_Position = clip_from_world * vec4(position, 1.0);
}
