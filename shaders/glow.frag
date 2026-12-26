#version 440

// The quit button: a × in a patch of warm light that has no outline. The light
// falls off through the colours of a tone (QuitGlow.qml), and slow noise bends
// it so that it never reads as a shape.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float heat;     // 0: only the ×, 1: fully lit
    float flare;    // 1 while pressed
    float drift;    // moves the noise
    float corner;   // radius of the window corner the light must stay inside
    vec2 area;      // item size
    vec2 source;    // centre of the ×
    // The tone, from the outermost trace of light to the brightest part ...
    vec4 rim;
    vec4 ember;
    vec4 body;
    vec4 core;
    vec4 wire;      // ... the hot edge around the ×
    vec4 strokes;   // ... and the × itself
};

float hash(vec2 p)
{
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

float noise(vec2 p)
{
    vec2 i = floor(p), f = fract(p);
    f = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}

// Premultiplied "over".
vec4 over(vec4 top, vec4 below)
{
    return top + below * (1.0 - top.a);
}

void main()
{
    vec2 p = qt_TexCoord0 * area;
    vec2 d = p - source;
    float px = fwidth(p.x);

    // Slow noise pushes the light around a little, more so further out.
    vec2 q = p / 78.0;
    vec2 sway = vec2(noise(q + vec2(drift, 3.7)), noise(q + vec2(8.1, -drift))) - 0.5;
    vec2 e = d + 30.0 * sway * smoothstep(0.0, 70.0, length(d));

    // A small bright patch on the × inside a wide spill that pours in from the window's
    // corner and runs further along the top than down the side.
    float grow = mix(0.55, 1.0, heat) + 0.12 * flare;
    vec2 c = (p - vec2(area.x, 0.0) + 30.0 * sway) / vec2(1.45, 1.0);
    float near = exp(-dot(e, e) / (430.0 * grow * grow));
    float mid = exp(-dot(e, e) / (1900.0 * grow * grow));
    float spill = exp(-dot(c, c) / (4600.0 * grow * grow));
    float light = (0.46 * near + 0.30 * mid + 0.34 * spill) * heat * (1.0 + 0.22 * flare);
    // Nothing left at the item's own edges.
    light *= smoothstep(0.0, 70.0, p.x) * smoothstep(0.0, 60.0, area.y - p.y);

    vec3 tint = mix(rim.rgb, ember.rgb, smoothstep(0.0, 0.20, light));
    tint = mix(tint, body.rgb, smoothstep(0.12, 0.75, light));
    tint = mix(tint, core.rgb, smoothstep(0.75, 1.3, light));
    float a = min(light, 1.0);
    // Covers less than it emits: glows on dark images, still tints white ones.
    vec4 glow = vec4(tint * a, a * 0.85);

    // The ×: two round-ended strokes.
    vec2 s = abs(vec2(d.x + d.y, d.x - d.y)) * 0.70710678;
    float x = min(length(vec2(max(s.x - 5.0, 0.0), s.y)), length(vec2(s.x, max(s.y - 5.0, 0.0)))) - 1.0;
    float stroke = clamp(0.5 - x / px, 0.0, 1.0);
    vec4 mark = vec4(mix(vec3(0.86, 0.84, 0.81), strokes.rgb, heat), 1.0) * stroke;
    // Around the strokes: a soft shadow that turns into the edge of a hot wire.
    // Keeps the × readable on white.
    float sx = max(x, 0.0);
    vec4 shade = vec4(mix(vec3(0.0), wire.rgb, heat), 1.0)
        * (mix(0.58, 0.62, heat) * exp(-sx * sx / mix(11.0, 26.0, heat)));

    vec4 col = over(mark, over(shade, glow));

    // Half a step of noise against banding, only where there is light.
    col.rgb += (hash(gl_FragCoord.xy) - 0.5) / 255.0 * step(0.002, a);

    // The window corner is rounded; the light ends with the window.
    vec2 k = max(vec2(p.x - area.x, -p.y) + corner, 0.0);
    float mask = clamp(0.5 - (length(k) - corner) / px, 0.0, 1.0);
    fragColor = max(col, 0.0) * (mix(1.0, mask, step(0.5, corner)) * qt_Opacity);
}
