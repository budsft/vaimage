import QtQuick
import Vaimage

// Bottom-centre control strip; fades in when the pointer comes near.
Item {
    id: pane

    required property var imageViewer
    required property var imageCanvas
    required property var appWindow
    property bool shown: false
    readonly property alias hovered: hover.hovered

    implicitWidth: bar.width
    implicitHeight: bar.height + nameLabel.height + 8
    opacity: shown ? 1 : 0
    visible: opacity > 0.01
    Behavior on opacity { NumberAnimation { duration: 140; easing.type: Easing.OutQuad } }

    HoverHandler { id: hover }

    Text {
        id: nameLabel
        anchors.horizontalCenter: bar.horizontalCenter
        anchors.bottom: bar.top
        anchors.bottomMargin: 8
        width: Math.min(implicitWidth, pane.appWindow.width - 40)
        elide: Text.ElideMiddle
        horizontalAlignment: Text.AlignHCenter
        text: pane.imageViewer.isArchive ? pane.imageViewer.containerName + "  ›  " + pane.imageViewer.fileName : pane.imageViewer.fileName
        color: "white"
        font.pixelSize: 12
        style: Text.Outline
        styleColor: "#90000000"
    }

    Rectangle {
        id: bar
        anchors.bottom: parent.bottom
        width: row.implicitWidth + 16
        height: row.implicitHeight + 12
        radius: 14
        color: "#d91a1a1c"
        border.color: "#2effffff"

        Row {
            id: row
            anchors.centerIn: parent
            spacing: 2

            PaneButton { icon: "go-first"; tip: "First (Home)"; onClicked: pane.imageViewer.first() }
            PaneButton { icon: "go-previous"; tip: "Previous (←)"; onClicked: pane.imageViewer.prev() }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                width: Math.max(implicitWidth, 64)
                horizontalAlignment: Text.AlignHCenter
                text: pane.imageViewer.count > 0 ? (pane.imageViewer.index + 1) + " / " + pane.imageViewer.count : "–"
                color: "white"
                font.pixelSize: 13
                font.features: { "tnum": 1 }
            }
            PaneButton { icon: "go-next"; tip: "Next (→)"; onClicked: pane.imageViewer.next() }
            PaneButton { icon: "go-last"; tip: "Last (End)"; onClicked: pane.imageViewer.last() }

            Rectangle { width: 1; height: 22; color: "#33ffffff"; anchors.verticalCenter: parent.verticalCenter }

            PaneButton {
                icon: "zoom-fit-best"
                tip: pane.appWindow.fitModeName(pane.imageCanvas.fitMode) + " (Z cycles)"
                checked: !pane.imageCanvas.freeZoom
                onClicked: {
                    if (pane.imageCanvas.freeZoom) pane.imageCanvas.resetView();
                    else pane.imageCanvas.fitMode = (pane.imageCanvas.fitMode + 1) % 6;
                    pane.appWindow.osd(pane.appWindow.fitModeName(pane.imageCanvas.fitMode));
                }
            }
            PaneButton {
                icon: "zoom-out"
                tip: "Zoom out (−)"
                onClicked: pane.imageCanvas.zoomAt(0.8, pane.appWindow.width / 2, pane.appWindow.height / 2)
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                width: 46
                horizontalAlignment: Text.AlignHCenter
                text: Math.round(pane.imageCanvas.zoomPercent) + "%"
                color: "#e0e0e0"
                font.pixelSize: 12
                font.features: { "tnum": 1 }
                MouseArea {
                    anchors.fill: parent
                    onClicked: pane.imageCanvas.setZoomPercentAt(100, pane.appWindow.width / 2, pane.appWindow.height / 2)
                }
            }
            PaneButton {
                icon: "zoom-in"
                tip: "Zoom in (+)"
                onClicked: pane.imageCanvas.zoomAt(1.25, pane.appWindow.width / 2, pane.appWindow.height / 2)
            }
            PaneButton { icon: "object-rotate-right"; tip: "Rotate (R)"; onClicked: pane.imageCanvas.rotate(1) }

            Rectangle { width: 1; height: 22; color: "#33ffffff"; anchors.verticalCenter: parent.verticalCenter }

            PaneButton {
                icon: pane.appWindow.slideshow ? "media-playback-pause" : "media-playback-start"
                tip: "Slideshow (S)"
                checked: pane.appWindow.slideshow
                onClicked: pane.appWindow.slideshow = !pane.appWindow.slideshow
            }
            PaneButton {
                icon: pane.appWindow.fullscreen ? "view-restore" : "view-fullscreen"
                tip: "Fullscreen (F)"
                onClicked: pane.appWindow.toggleFullscreen()
            }
            PaneButton { icon: "application-menu"; tip: "Menu (M)"; onClicked: pane.appWindow.toggleMenu() }
        }
    }
}
