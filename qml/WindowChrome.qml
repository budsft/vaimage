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

    readonly property real px: pointer.mouseX
    readonly property real py: pointer.mouseY
    readonly property bool active: pointer.containsMouse && !appWindow.cursorHidden
    readonly property bool nearTop: forced || active && py < 64 && Math.abs(px - width / 2) < 120
    /// The pointer is on one of the controls (keeps the cursor from hiding).
    readonly property bool hovered: dragArea.containsMouse || quitArea.containsMouse
    readonly property bool nearTopRight: forced || active && py < 72 && px > width - 96

    // Drag handle: moves the window. The canvas itself drags the image.
    Rectangle {
        id: handle
        anchors.horizontalCenter: parent.horizontalCenter
        y: 8
        width: 64
        height: 46
        radius: 12
        color: dragArea.containsMouse ? "#e62c2c30" : "#d91a1a1c"
        border.color: "#2effffff"
        opacity: (chrome.nearTop || dragArea.containsMouse || dragArea.pressed) && !chrome.appWindow.fullscreen ? 1 : 0
        visible: opacity > 0.01
        Behavior on opacity { NumberAnimation { duration: 140; easing.type: Easing.OutQuad } }

        Image {
            anchors.horizontalCenter: parent.horizontalCenter
            y: 5
            width: 24
            height: 24
            sourceSize: Qt.size(24, 24)
            source: "qrc:/qt/qml/Vaimage/packaging/icons/vaimage-small.svg"
            asynchronous: true
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 4
            text: "vaimage"
            color: "#b0ffffff"
            font.pixelSize: 9
            font.letterSpacing: 0.5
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

    // Quit: top right, in fullscreen too.
    Rectangle {
        id: quitButton
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: chrome.appWindow.fullscreen ? 14 : 10
        width: 28
        height: 28
        radius: width / 2
        color: quitArea.containsMouse ? "#e5484d" : "#d91a1a1c"
        border.color: quitArea.containsMouse ? "transparent" : "#2effffff"
        opacity: chrome.nearTopRight || quitArea.containsMouse ? 1 : 0
        visible: opacity > 0.01
        Behavior on opacity { NumberAnimation { duration: 140; easing.type: Easing.OutQuad } }

        Repeater {
            model: [45, -45]
            Rectangle {
                required property int modelData
                anchors.centerIn: parent
                width: 12
                height: 2
                radius: 1
                rotation: modelData
                color: quitArea.containsMouse ? "white" : "#c8c8c8"
            }
        }
        MouseArea {
            id: quitArea
            anchors.fill: parent
            hoverEnabled: true
            onClicked: chrome.appWindow.close()
        }
    }
}
