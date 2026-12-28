import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import Vaimage

// The "M" menu: in-window overlay with actions and settings. Loaded on first
// use only, so Kirigami/QQC2 never slow down startup.
Item {
    id: overlay

    required property var imageViewer
    required property var imageCanvas
    required property var appWindow
    property bool opened: false
    property alias currentTab: tabs.currentIndex
    signal closed

    function open() {
        opened = true;
        card.forceActiveFocus();
    }

    function close() {
        if (!opened)
            return;
        opened = false;
        Settings.save();
        closed();
    }

    function run(action) {
        close();
        action();
    }

    visible: opacity > 0
    opacity: opened ? 1 : 0
    Behavior on opacity { NumberAnimation { duration: 120 } }

    Rectangle {
        anchors.fill: parent
        color: "#8c000000"
        radius: overlay.imageCanvas.radius
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onClicked: overlay.close()
            onWheel: {}
        }
    }

    Rectangle {
        id: card

        Kirigami.Theme.colorSet: Kirigami.Theme.Window
        Kirigami.Theme.inherit: false

        anchors.centerIn: parent
        width: Math.min(parent.width - 24, 620)
        height: Math.min(parent.height - 24, 680)
        radius: 12
        color: Kirigami.Theme.backgroundColor
        border.color: Qt.rgba(Kirigami.Theme.textColor.r, Kirigami.Theme.textColor.g, Kirigami.Theme.textColor.b, 0.15)
        scale: overlay.opened ? 1 : 0.97
        Behavior on scale { NumberAnimation { duration: 120 } }

        Keys.onPressed: e => {
            if (e.key === Qt.Key_Escape || e.key === Qt.Key_M) {
                overlay.close();
                e.accepted = true;
            }
        }

        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onWheel: {}
        }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.smallSpacing

            RowLayout {
                Layout.fillWidth: true
                Kirigami.Heading {
                    level: 2
                    text: "vaimage"
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    elide: Text.ElideMiddle
                    opacity: 0.7
                    text: overlay.imageViewer.count > 0 ? "  " + (overlay.imageViewer.index + 1) + " / " + overlay.imageViewer.count + "  ·  " + overlay.imageViewer.fileName : ""
                }
                QQC2.ToolButton {
                    icon.name: "window-close"
                    onClicked: overlay.close()
                }
            }

            QQC2.TabBar {
                id: tabs
                Layout.fillWidth: true
                QQC2.TabButton { text: "File" }
                QQC2.TabButton { text: "View" }
                QQC2.TabButton { text: "Navigation" }
                QQC2.TabButton { text: "Performance" }
                QQC2.TabButton { text: "Keys" }
            }

            StackLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                currentIndex: tabs.currentIndex

                // ------------------------------------------------ File
                QQC2.ScrollView {
                    contentWidth: availableWidth
                    ColumnLayout {
                        width: parent.width
                        spacing: Kirigami.Units.smallSpacing

                        GridLayout {
                            Layout.fillWidth: true
                            columns: 2
                            columnSpacing: Kirigami.Units.smallSpacing
                            rowSpacing: Kirigami.Units.smallSpacing
                            QQC2.Button { Layout.fillWidth: true; icon.name: "document-open"; text: "Open file…  (Ctrl+O)"; onClicked: overlay.run(() => overlay.appWindow.openFileDialog(false)) }
                            QQC2.Button { Layout.fillWidth: true; icon.name: "folder-open"; text: "Open folder…  (Ctrl+Shift+O)"; onClicked: overlay.run(() => overlay.appWindow.openFileDialog(true)) }
                            QQC2.Button { Layout.fillWidth: true; icon.name: "go-previous-view"; text: "Previous folder/archive  ["; onClicked: overlay.run(() => overlay.imageViewer.prevContainer()) }
                            QQC2.Button { Layout.fillWidth: true; icon.name: "go-next-view"; text: "Next folder/archive  ]"; onClicked: overlay.run(() => overlay.imageViewer.nextContainer()) }
                            QQC2.Button { Layout.fillWidth: true; icon.name: "edit-copy"; text: "Copy image  (Ctrl+C)"; enabled: overlay.imageCanvas.hasImage; onClicked: overlay.run(() => overlay.imageViewer.copyImage()) }
                            QQC2.Button { Layout.fillWidth: true; icon.name: "edit-copy-path"; text: "Copy path  (Ctrl+Shift+C)"; onClicked: overlay.run(() => overlay.imageViewer.copyPath()) }
                            QQC2.Button { Layout.fillWidth: true; icon.name: "view-refresh"; text: "Reload  (F5)"; onClicked: overlay.run(() => overlay.imageViewer.reload()) }
                        }

                        Kirigami.Separator { Layout.fillWidth: true; Layout.topMargin: Kirigami.Units.smallSpacing }
                        QQC2.Label {
                            Layout.fillWidth: true
                            wrapMode: Text.WrapAnywhere
                            opacity: 0.8
                            visible: overlay.imageViewer.containerPath.length > 0
                            text: (overlay.imageViewer.isArchive ? "Archive: " : "Folder: ") + overlay.imageViewer.containerPath
                                  + (overlay.imageViewer.imageWidth > 0 ? "\nImage: " + overlay.imageViewer.imageWidth + " × " + overlay.imageViewer.imageHeight : "")
                        }

                        Kirigami.Heading { level: 4; text: "Recent"; visible: Settings.recent.length > 0; Layout.topMargin: Kirigami.Units.smallSpacing }
                        Repeater {
                            model: Settings.recent
                            QQC2.ItemDelegate {
                                required property string modelData
                                Layout.fillWidth: true
                                icon.name: /\.(zip|cbz|rar|cbr|7z|cb7|tar|cbt)$/i.test(modelData) ? "application-zip" : "folder-pictures"
                                text: modelData
                                onClicked: overlay.run(() => overlay.imageViewer.open(modelData))
                            }
                        }
                    }
                }

                // ------------------------------------------------ View
                QQC2.ScrollView {
                    contentWidth: availableWidth
                    Kirigami.FormLayout {
                        width: parent.width

                        QQC2.ComboBox {
                            Kirigami.FormData.label: "Fit mode:"
                            model: [0, 1, 2, 3, 4, 5].map(i => overlay.appWindow.fitModeName(i))
                            currentIndex: overlay.imageCanvas.fitMode
                            onActivated: i => overlay.imageCanvas.fitMode = i
                        }
                        QQC2.CheckBox {
                            text: "Keep zoom level when changing images"
                            checked: Settings.keepZoom
                            onToggled: Settings.keepZoom = checked
                        }
                        QQC2.CheckBox {
                            text: "Sharp pixels when zoomed in (≥ 300%)"
                            checked: Settings.pixelatedZoom
                            onToggled: Settings.pixelatedZoom = checked
                        }
                        QQC2.CheckBox {
                            text: "Checkerboard behind transparency"
                            checked: Settings.checkerboard
                            onToggled: Settings.checkerboard = checked
                        }
                        QQC2.CheckBox {
                            text: "Resize window to fit each image"
                            checked: Settings.resizeWindowToImage
                            onToggled: Settings.resizeWindowToImage = checked
                        }
                        QQC2.CheckBox {
                            text: "Always show the control pane"
                            checked: Settings.paneAlwaysVisible
                            onToggled: Settings.paneAlwaysVisible = checked
                        }

                        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Appearance" }

                        RowLayout {
                            Kirigami.FormData.label: "Background:"
                            spacing: Kirigami.Units.smallSpacing
                            Repeater {
                                model: ["#000000", "#141414", "#2b2b2b", "#808080", "#f2f2f2"]
                                Rectangle {
                                    required property string modelData
                                    width: 24
                                    height: 24
                                    radius: 6
                                    color: modelData
                                    border.width: Settings.background.toLowerCase() === modelData ? 2 : 1
                                    border.color: Settings.background.toLowerCase() === modelData ? Kirigami.Theme.highlightColor : "#55888888"
                                    MouseArea { anchors.fill: parent; onClicked: Settings.background = parent.modelData }
                                }
                            }
                            QQC2.TextField {
                                implicitWidth: 90
                                text: Settings.background
                                validator: RegularExpressionValidator { regularExpression: /#[0-9a-fA-F]{6}/ }
                                onEditingFinished: Settings.background = text
                            }
                        }
                        RowLayout {
                            Kirigami.FormData.label: "Window opacity:"
                            QQC2.Slider {
                                Layout.preferredWidth: 200
                                from: 0
                                to: 1
                                value: Settings.backgroundOpacity
                                onMoved: Settings.backgroundOpacity = value
                            }
                            QQC2.Label { text: Math.round(Settings.backgroundOpacity * 100) + "%" }
                        }
                        RowLayout {
                            Kirigami.FormData.label: "Corner radius:"
                            QQC2.Slider {
                                Layout.preferredWidth: 200
                                from: 0
                                to: 40
                                stepSize: 1
                                value: Settings.cornerRadius
                                onMoved: Settings.cornerRadius = value
                            }
                            QQC2.Label { text: Math.round(Settings.cornerRadius) + " px" }
                        }
                        RowLayout {
                            Kirigami.FormData.label: "Quit button glow:"
                            spacing: Kirigami.Units.smallSpacing
                            Repeater {
                                model: ["red", "amber", "plum"]
                                // The lit window corner in miniature.
                                QQC2.AbstractButton {
                                    id: swatch
                                    required property string modelData
                                    readonly property bool current: Settings.quitGlow === modelData
                                    implicitWidth: 66
                                    implicitHeight: 44
                                    text: modelData[0].toUpperCase() + modelData.slice(1)
                                    Accessible.role: Accessible.RadioButton
                                    Accessible.checked: current
                                    onClicked: Settings.quitGlow = modelData
                                    QQC2.ToolTip.text: text
                                    QQC2.ToolTip.visible: hovered
                                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                                    background: Rectangle {
                                        radius: 6
                                        color: Settings.background
                                    }
                                    contentItem: Item {
                                        QuitGlow {
                                            anchors.fill: parent
                                            tone: swatch.modelData
                                            heat: 1
                                            flare: swatch.down ? 1 : 0
                                            area: Qt.size(120, 80)
                                            corner: 6 * area.width / width
                                        }
                                        Rectangle {
                                            anchors.fill: parent
                                            radius: 6
                                            color: "transparent"
                                            border.width: swatch.current || swatch.visualFocus ? 2 : 1
                                            border.color: swatch.current || swatch.visualFocus ? Kirigami.Theme.highlightColor : "#55888888"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // ------------------------------------------------ Navigation
                QQC2.ScrollView {
                    contentWidth: availableWidth
                    Kirigami.FormLayout {
                        width: parent.width

                        QQC2.CheckBox {
                            Kirigami.FormData.label: "Mouse:"
                            text: "Click left / right half for previous / next"
                            checked: Settings.clickNavigation
                            onToggled: Settings.clickNavigation = checked
                        }
                        QQC2.CheckBox {
                            text: "Double-click toggles fullscreen"
                            checked: Settings.doubleClickFullscreen
                            onToggled: Settings.doubleClickFullscreen = checked
                        }
                        QQC2.ComboBox {
                            Kirigami.FormData.label: "Mouse wheel:"
                            model: ["Scrolls the image", "Changes image", "Zooms"]
                            currentIndex: Settings.wheelAction
                            onActivated: i => Settings.wheelAction = i
                        }
                        QQC2.ComboBox {
                            Kirigami.FormData.label: "Side wheel / tilt:"
                            model: ["Scrolls left / right", "Changes image", "Zooms (right = in)", "Zooms (left = in)"]
                            currentIndex: Settings.sideWheelAction
                            onActivated: i => Settings.sideWheelAction = i
                        }
                        QQC2.CheckBox {
                            Kirigami.FormData.label: "At the ends:"
                            text: "Continue into next / previous folder or archive"
                            checked: Settings.crossContainer
                            onToggled: Settings.crossContainer = checked
                        }
                        QQC2.CheckBox {
                            text: "Wrap around"
                            enabled: !Settings.crossContainer
                            checked: Settings.wrapAround
                            onToggled: Settings.wrapAround = checked
                        }
                        QQC2.ComboBox {
                            Kirigami.FormData.label: "Sort by:"
                            model: ["Name", "Name (descending)", "Date modified", "Date modified (newest first)", "Size", "Size (largest first)"]
                            currentIndex: Settings.sortMode
                            onActivated: i => Settings.sortMode = i
                        }
                        QQC2.SpinBox {
                            Kirigami.FormData.label: "Slideshow interval (s):"
                            from: 1
                            to: 600
                            value: Math.round(Settings.slideshowSeconds)
                            onValueModified: Settings.slideshowSeconds = value
                        }
                    }
                }

                // ------------------------------------------------ Performance
                QQC2.ScrollView {
                    contentWidth: availableWidth
                    Kirigami.FormLayout {
                        width: parent.width

                        QQC2.SpinBox {
                            Kirigami.FormData.label: "Preload ahead:"
                            from: 0
                            to: 12
                            value: Settings.prefetchAhead
                            onValueModified: Settings.prefetchAhead = value
                        }
                        QQC2.SpinBox {
                            Kirigami.FormData.label: "Keep behind:"
                            from: 0
                            to: 6
                            value: Settings.prefetchBehind
                            onValueModified: Settings.prefetchBehind = value
                        }
                        QQC2.SpinBox {
                            Kirigami.FormData.label: "Decoded image cache (MB):"
                            from: 64
                            to: 16384
                            stepSize: 64
                            value: Settings.cacheMb
                            onValueModified: Settings.cacheMb = value
                        }
                        QQC2.Label {
                            Kirigami.FormData.label: "Last decode:"
                            text: overlay.imageViewer.decodeMs.toFixed(1) + " ms"
                        }
                        QQC2.Label {
                            Layout.maximumWidth: 360
                            wrapMode: Text.Wrap
                            opacity: 0.7
                            text: "Large JPEGs are first decoded at screen size (DCT scaling); full resolution is loaded automatically when you zoom past it."
                        }
                        Kirigami.Separator { Kirigami.FormData.isSection: true }
                        QQC2.Button {
                            text: "Restore defaults"
                            icon.name: "edit-undo"
                            onClicked: Settings.reset()
                        }
                        QQC2.Label {
                            Kirigami.FormData.label: "Config file:"
                            text: Settings.configPath()
                            opacity: 0.7
                        }
                    }
                }

                // ------------------------------------------------ Keys
                QQC2.ScrollView {
                    contentWidth: availableWidth
                    GridLayout {
                        width: parent.width
                        columns: 2
                        columnSpacing: Kirigami.Units.largeSpacing
                        rowSpacing: 2
                        Repeater {
                            model: [
                                ["Click left / right half", "Previous / next"],
                                ["→ ← PgDn PgUp", "Next / previous"],
                                ["Wheel, Shift+wheel", "Scroll up / down, left / right"],
                                ["Side wheel, wheel tilt", "Scroll left / right"],
                                ["Space / Shift+Space", "Scroll page, then next / previous"],
                                ["Home / End", "First / last"],
                                ["] [  or  Ctrl+→ ←", "Next / previous folder or archive"],
                                ["F, F11, Enter, middle click, double click", "Toggle fullscreen"],
                                ["Esc", "Close menu / leave fullscreen"],
                                ["M, right click", "This menu"],
                                ["Z", "Cycle fit mode"],
                                ["0 / W", "Reset to fit mode"],
                                ["1 / 2", "100% / 200%"],
                                ["Ctrl+wheel, + / −", "Zoom in / out"],
                                ["Drag", "Pan a zoomed image"],
                                ["Top middle handle", "Move the window"],
                                ["R / Shift+R (L)", "Rotate right / left"],
                                ["H / V", "Flip horizontal / vertical"],
                                ["Ctrl+O / Ctrl+Shift+O", "Open file / folder"],
                                ["Ctrl+C / Ctrl+Shift+C", "Copy image / path"],
                                ["S", "Slideshow"],
                                ["I", "Info overlay"],
                                ["F5", "Reload"],
                                ["Q, Ctrl+W", "Quit"]
                            ].reduce((a, r) => a.concat(r), [])
                            QQC2.Label {
                                required property string modelData
                                required property int index
                                text: modelData
                                font.bold: index % 2 === 0
                                opacity: index % 2 === 0 ? 1 : 0.8
                            }
                        }
                    }
                }
            }
        }
    }
}
