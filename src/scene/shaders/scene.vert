#version 100

uniform mat4 clip_from_world;

attribute vec3 position;
attribute vec4 color;
attribute vec2 tex_coord;

varying vec4 v_color;
varying vec2 v_tex_coord;

void main() {
    v_color = color;
    v_tex_coord = tex_coord;
    gl_Position = clip_from_world * vec4(position, 1.0);
}
