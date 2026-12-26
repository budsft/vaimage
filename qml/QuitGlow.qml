import QtQuick

// The light of the quit button and the × in it (shaders/glow.frag), without any
// behaviour: the window chrome animates it, the menu shows it as a swatch.
ShaderEffect {
    /// One of the keys of `tones`; anything else is amber.
    property string tone: "amber"

    // From the outermost trace of light to the brightest part, then the hot
    // edge around the × and the × itself.
    readonly property var tones: ({
        red: { rim: "#6d28a0", ember: "#c4122f", body: "#f5363d", core: "#ff8f78", wire: "#7d0416", strokes: "#fff1ec" },
        amber: { rim: "#8c339e", ember: "#ed5c14", body: "#ff9e21", core: "#ffc75c", wire: "#a83305", strokes: "#fff7e6" },
        plum: { rim: "#4c1d95", ember: "#74206f", body: "#a8389e", core: "#d873cb", wire: "#450a47", strokes: "#fdf0fd" }
    })
    readonly property var colors: tones[tone] ?? tones.amber

    // Uniforms.
    property real heat: 0
    property real flare: 0
    property real drift: 0
    /// Radius of the corner the light must stay inside.
    property real corner: 0
    /// Size of the lit area in the shader's own units; larger than the item
    /// draws it scaled down.
    property size area: Qt.size(width, height)
    /// Centre of the ×, in the same units.
    property point source: Qt.point(area.width - 24, 24)
    readonly property color rim: colors.rim
    readonly property color ember: colors.ember
    readonly property color body: colors.body
    readonly property color core: colors.core
    readonly property color wire: colors.wire
    readonly property color strokes: colors.strokes

    fragmentShader: "qrc:/vaimage/shaders/glow.frag.qsb"
}
