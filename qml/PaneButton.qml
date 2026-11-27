import QtQuick
import org.kde.kirigami as Kirigami

Rectangle {
    id: btn

    property string icon
    property string tip
    property bool checked: false
    signal clicked

    implicitWidth: 34
    implicitHeight: 34
    radius: 9
    color: area.pressed ? "#40ffffff" : (area.containsMouse || checked ? "#26ffffff" : "transparent")

    Kirigami.Icon {
        anchors.centerIn: parent
        width: 20
        height: 20
        source: btn.icon
        color: "white"
        isMask: true
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton
        onClicked: btn.clicked()
    }

    Rectangle {
        visible: area.containsMouse && btn.tip.length > 0
        anchors.bottom: parent.top
        anchors.bottomMargin: 8
        anchors.horizontalCenter: parent.horizontalCenter
        width: tipText.implicitWidth + 14
        height: tipText.implicitHeight + 8
        radius: 6
        color: "#e6202022"
        Text {
            id: tipText
            anchors.centerIn: parent
            text: btn.tip
            color: "white"
            font.pixelSize: 11
        }
    }
}
