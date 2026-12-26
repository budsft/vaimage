import QtQuick

// Window chrome that shows up when the pointer comes near it: a drag handle
// at the top middle and a quit button at the top right. Loaded by URL after the first frame, like the pane.
Item {
    id: chrome

    required property var appWindow
    /// The canvas MouseArea: its hover position drives what is shown.
    required property var pointer
    /// --screenshot op "chrome": show everything regardless of the pointer.
    property bool forced: false
    /// --screenshot op "quithover": light the quit button up.
    property bool forcedQuitHover: false
    /// Radius of the window's corners, 0 when they are square.
    property real cornerRadius: 0
    /// Colour of the quit button's light, see QuitGlow.
    property string quitTone: "amber"

    readonly property real px: pointer.mouseX
    readonly property real py: pointer.mouseY
    readonly property bool active: pointer.containsMouse && !appWindow.cursorHidden
    readonly property bool nearTop: forced || active && py < 64 && Math.abs(px - width / 2) < 120
    /// The pointer is on one of the controls (keeps the cursor from hiding).
    readonly property bool hovered: dragArea.containsMouse || quitArea.containsMouse
    readonly property bool nearTopRight: forced || active && py < 72 && px > width - 96

    // Drag handle: a pill with the app icon between two
    // rows of dots and the name underneath. It moves the window; the canvas
    // itself drags the image.
    Item {
        id: handle
        anchors.horizontalCenter: parent.horizontalCenter
        y: 8
        width: pill.width
        height: pill.height + 2 + nameLabel.height
        opacity: (chrome.nearTop || dragArea.containsMouse || dragArea.pressed) && !chrome.appWindow.fullscreen ? 1 : 0
        visible: opacity > 0.01
        Behavior on opacity { NumberAnimation { duration: 140; easing.type: Easing.OutQuad } }

        Rectangle {
            id: pill
            width: grip.implicitWidth + 30
            // Leaves a little air above and below the icon.
            height: 34
            radius: height / 2
            color: dragArea.containsMouse ? "#e62c2c30" : "#d91a1a1c"
            border.color: "#2effffff"

            Row {
                id: grip
                anchors.centerIn: parent
                spacing: 9

                component Dots: Row {
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 6
                    Repeater {
                        model: 3
                        Rectangle { width: 6; height: 6; radius: 3; color: "#a0ffffff" }
                    }
                }

                Dots {}
                Image {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 18
                    height: 18
                    sourceSize: Qt.size(18, 18)
                    source: "qrc:/qt/qml/Vaimage/packaging/icons/vaimage-small.svg"
                    asynchronous: true
                }
                Dots {}
            }

            MouseArea {
                id: dragArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.SizeAllCursor
                property point start
                onPressed: m => start = Qt.point(m.x, m.y)
                onPositionChanged: m => {
                    if (pressed && Math.abs(m.x - start.x) + Math.abs(m.y - start.y) > 4)
                        chrome.appWindow.startSystemMove();
                }
                onDoubleClicked: chrome.appWindow.toggleFullscreen()
            }
        }

        // Styled like the file name above the bottom pane.
        Text {
            id: nameLabel
            anchors.horizontalCenter: pill.horizontalCenter
            anchors.top: pill.bottom
            anchors.topMargin: 2
            text: "vaimage"
            color: "white"
            font.pixelSize: 11
            style: Text.Outline
            styleColor: "#90000000"
        }
    }

    // Quit: top right, in fullscreen too. A bare × that warms up as the pointer
    // comes closer and lights up the corner when it is on it.
    QuitGlow {
        id: quitButton

        readonly property bool lit: quitArea.containsMouse || chrome.forcedQuitHover
        // 0 at the edge of the zone, 1 at the button.
        readonly property real closeness: chrome.nearTopRight && !chrome.forced
            ? Math.max(0, 1 - Math.hypot(chrome.px - chrome.width + width - source.x, chrome.py - source.y) / 90) : 0

        tone: chrome.quitTone
        heat: lit ? 1 : 0.3 * closeness
        flare: quitArea.pressed ? 1 : 0
        corner: chrome.cornerRadius
        source: Qt.point(width - quitArea.inset - quitArea.width / 2, quitArea.inset + quitArea.height / 2)

        anchors.right: parent.right
        anchors.top: parent.top
        width: 210
        height: 170
        opacity: chrome.nearTopRight || lit ? 1 : 0
        visible: opacity > 0.01

        // Lights up quickly, cools down slowly. The durations go by targetValue:
        // one bound to `lit` would only change after the animation has started.
        Behavior on opacity {
            id: fading
            NumberAnimation { duration: fading.targetValue > 0 ? 160 : 520; easing.type: Easing.OutQuad }
        }
        Behavior on heat {
            id: heating
            NumberAnimation { duration: heating.targetValue === 1 ? 280 : 620; easing.type: Easing.OutCubic }
        }
        Behavior on flare { NumberAnimation { duration: 120; easing.type: Easing.OutQuad } }

        // The light stirs when lit and then comes to rest, rather than looping:
        // a running animation makes the render loop draw every vsync.
        onLitChanged: if (lit) {
            stir.to = drift + 1.5;
            stir.restart();
        }
        NumberAnimation {
            id: stir
            target: quitButton
            property: "drift"
            duration: 5000
            easing.type: Easing.OutCubic
        }

        MouseArea {
            id: quitArea
            readonly property int inset: chrome.appWindow.fullscreen ? 14 : 10
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: inset
            width: 28
            height: 28
            hoverEnabled: true
            onClicked: chrome.appWindow.close()
        }
    }
}
