#version 440

layout(location = 0) in vec2 vPos;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float radius;
    vec2 itemSize;
    vec4 bgColor;   // premultiplied
    vec4 uvRow0;    // uv.x = dot(xy, pos) + z
    vec4 uvRow1;    // uv.y = dot(xy, pos) + z
    vec4 flags;     // x: has image, y: checkerboard under transparency
    vec4 tileRect;  // draw only where tileRect.xy <= uv < tileRect.zw
    vec4 tileMap;   // texture uv = (uv - tileMap.xy) * tileMap.zw
};

layout(binding = 1) uniform sampler2D tex;

void main()
{
    vec2 uv = vec2(dot(uvRow0.xy, vPos) + uvRow0.z, dot(uvRow1.xy, vPos) + uvRow1.z);
    // Sample in uniform control flow so mip selection is well defined.
    vec4 c = texture(tex, (uv - tileMap.xy) * tileMap.zw);
    // Derivatives before any discard (undefined after it).
    vec2 fw = max(fwidth(uv), vec2(1e-7));
    // Tiles of a large image only cover their own part of it.
    if (any(lessThan(uv, tileRect.xy)) || any(greaterThanEqual(uv, tileRect.zw)))
        discard;

    // Antialiased image edge: distance to the uv rect in screen pixels.
    vec2 e = min(uv, 1.0 - uv) / fw;
    float inside = clamp(min(e.x, e.y) + 0.5, 0.0, 1.0) * flags.x;

    if (flags.y > 0.5) {
        vec2 cell = floor(vPos / 12.0);
        float k = mod(cell.x + cell.y, 2.0);
        vec4 chk = vec4(vec3(mix(0.30, 0.38, k)), 1.0);
        c = c + chk * (1.0 - c.a);
    }
    vec4 col = mix(bgColor, c, inside);

    // Rounded-rectangle window mask (signed distance, 1px AA).
    vec2 hs = itemSize * 0.5;
    vec2 q = abs(vPos - hs) - (hs - vec2(radius));
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    float mask = clamp(0.5 - d, 0.0, 1.0);

    fragColor = col * (mask * qt_Opacity);
}
