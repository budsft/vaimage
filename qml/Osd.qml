import QtQuick

// Short-lived message (zoom level, mode changes, …).
Rectangle {
    id: osd

    function show(msg) {
        label.text = msg;
        opacity = 1;
        hideTimer.restart();
    }

    width: label.implicitWidth + 28
    height: label.implicitHeight + 14
    radius: height / 2
    color: "#cc1c1c1e"
    border.color: "#33ffffff"
    opacity: 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: 160 } }

    Text {
        id: label
        anchors.centerIn: parent
        color: "white"
        font.pixelSize: 14
    }

    Timer {
        id: hideTimer
        interval: 1100
        onTriggered: osd.opacity = 0
    }
}
