#version 100

uniform mat4 clip_from_world;

attribute vec3 position;
attribute vec4 color;

varying vec4 v_color;

void main() {
    v_color = color;
    gl_Position = clip_from_world * vec4(position, 1.0);
}
