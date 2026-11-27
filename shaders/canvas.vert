#version 440

layout(location = 0) in vec4 qt_VertexPosition;
layout(location = 0) out vec2 vPos;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float radius;
    vec2 itemSize;
    vec4 bgColor;
    vec4 uvRow0;
    vec4 uvRow1;
    vec4 flags;
    vec4 tileRect;  // draw only where tileRect.xy <= uv < tileRect.zw
    vec4 tileMap;   // texture uv = (uv - tileMap.xy) * tileMap.zw
};

void main()
{
    vPos = qt_VertexPosition.xy;
    gl_Position = qt_Matrix * qt_VertexPosition;
}
