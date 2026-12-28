import QtQuick
import QtQuick.Window
import Vaimage

// Deliberately only QtQuick + our module at startup: the pane (Kirigami
// icons) and the menu (Kirigami/QQC2) are loaded lazily.
Window {
    id: win

    readonly property bool fullscreen: visibility === Window.FullScreen
    readonly property bool maximized: visibility === Window.Maximized
    property bool slideshow: false
    property bool showInfo: false
    property bool cursorHidden: false
    property int benchArm: 0
    property color bgBase: Settings.background
    // Size of the screen this window is on, in device pixels. `Screen` must be
    // read here: on a non-Item object (Viewer) it falls back to the primary
    // screen, which on multi-monitor / scaled setups is the wrong one.
    // Use the window's effective (fractional) ratio: Screen.devicePixelRatio
    // is the output's integer Wayland scale (3 for a 250% screen).
    readonly property int screenPxWidth: Math.round(Screen.width * win.devicePixelRatio)
    readonly property int screenPxHeight: Math.round(Screen.height * win.devicePixelRatio)
    // While the window is being mapped these pass through the primary screen
    // and the integer output scale; only hand the settled size to the viewer
    // (until then it uses the size remembered from the last run).
    onScreenPxWidthChanged: viewportSettle.restart()
    onScreenPxHeightChanged: viewportSettle.restart()
    Timer {
        id: viewportSettle
        interval: 250
        onTriggered: {
            viewer.viewportWidth = win.screenPxWidth;
            viewer.viewportHeight = win.screenPxHeight;
        }
    }

    width: Settings.windowWidth
    height: Settings.windowHeight
    minimumWidth: 200
    minimumHeight: 150
    // Applied when the window completes, so -f opens straight into fullscreen.
    visibility: viewer.startFullscreen ? Window.FullScreen : Window.Windowed
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint
    title: viewer.fileName.length > 0 ? viewer.fileName + " — vaimage" : "vaimage"

    function toggleFullscreen() {
        if (fullscreen)
            showNormal();
        else
            showFullScreen();
    }

    function osd(text) {
        osdItem.show(text);
    }

    function openMenu() {
        if (!menuLoader.item)
            menuLoader.setSource("SettingsOverlay.qml", { imageViewer: viewer, imageCanvas: canvas, appWindow: win });
        menuLoader.item.open();
    }

    function toggleMenu() {
        if (menuLoader.item && menuLoader.item.opened)
            menuLoader.item.close();
        else
            openMenu();
    }

    function openFileDialog(folder) {
        dialogLoader.active = true;
        dialogLoader.item.openDialog(folder);
    }

    function fitModeName(m) {
        return ["Fit (shrink only)", "Fit to window", "Fill window", "Fit width", "Fit height", "Original size"][m];
    }

    function resizeToImage() {
        if (!Settings.resizeWindowToImage || fullscreen || maximized || viewer.imageWidth <= 0)
            return;
        const dpr = Screen.devicePixelRatio;
        const maxW = Screen.desktopAvailableWidth * 0.9, maxH = Screen.desktopAvailableHeight * 0.9;
        let w = viewer.imageWidth / dpr, h = viewer.imageHeight / dpr;
        const s = Math.min(1, maxW / w, maxH / h);
        win.width = Math.max(minimumWidth, Math.round(w * s));
        win.height = Math.max(minimumHeight, Math.round(h * s));
    }

    onClosing: {
        if (!fullscreen && !maximized) {
            Settings.windowWidth = width;
            Settings.windowHeight = height;
        }
        Settings.save();
    }

    // --screenshot: once the image is up, run the ops, grab and quit.
    property bool shotStarted: false
    function runScreenshot() {
        shotStarted = true;
        const ops = viewer.screenshotOps.length > 0 ? viewer.screenshotOps.split(",") : [];
        let i = 0;
        const step = () => {
            if (i < ops.length) {
                const op = ops[i++];
                if (op === "menu") toggleMenu();
                else if (op === "pane") Settings.paneAlwaysVisible = true;
                else if (op === "chrome") chromeLoader.item.forced = true;
                else if (op === "quithover") chromeLoader.item.forcedQuitHover = true;
                else if (op === "next") viewer.next();
                else if (op === "fs") showFullScreen();
                else if (op.startsWith("zoom")) canvas.setZoomPercentAt(parseFloat(op.slice(4)), width / 2, height / 2);
                else if (op.startsWith("fit")) canvas.fitMode = parseInt(op.slice(3));
                else if (op === "r") canvas.rotate(1);
                else if (op === "h") canvas.flip(true);
                else if (op.startsWith("menutab")) { openMenu(); menuLoader.item.currentTab = parseInt(op.slice(7)); }
                shotTimer.start();
                return;
            }
            contentItem.grabToImage(r => {
                r.saveToFile(viewer.screenshotPath);
                viewer.quit();
            });
        };
        shotTimer.step = step;
        shotTimer.start();
    }
    Timer {
        id: shotTimer
        property var step
        interval: 700
        onTriggered: step()
    }

    onFrameSwapped: {
        if (!shotStarted && viewer.screenshotPath.length > 0 && canvas.hasImage)
            runScreenshot();
        if (benchArm > 0 && --benchArm === 0)
            viewer.presented();
    }

    Viewer {
        id: viewer

        prefetchAhead: Settings.prefetchAhead
        prefetchBehind: Settings.prefetchBehind
        cacheMb: Settings.cacheMb
        crossContainer: Settings.crossContainer
        wrapAround: Settings.wrapAround
        sortMode: Settings.sortMode
        // Decode previews big enough for fullscreen on this screen.

        onImageChanged: {
            canvas.newImage();
            Qt.callLater(win.resizeToImage);
        }
        onFrameIdChanged: if (benchActive) win.benchArm = 1
        onViewportWidthChanged: Settings.screenWidth = viewportWidth
        onViewportHeightChanged: Settings.screenHeight = viewportHeight
        onContainerPathChanged: if (containerPath.length > 0) Settings.addRecent(isArchive ? containerPath : (filePath.length > 0 ? filePath : containerPath))
    }

    ImageCanvas {
        id: canvas

        anchors.fill: parent
        frameId: viewer.frameId
        preloadFrameId: viewer.preloadFrameId
        tileFrameId: viewer.tileFrameId
        fitMode: Settings.fitMode
        keepView: Settings.keepZoom
        radius: win.fullscreen || win.maximized ? 0 : Settings.cornerRadius
        backgroundColor: Qt.rgba(win.bgBase.r, win.bgBase.g, win.bgBase.b, win.fullscreen ? 1 : Settings.backgroundOpacity)
        checkerboard: Settings.checkerboard
        pixelated: Settings.pixelatedZoom
        onNeedFullResolution: viewer.requestFullResolution()
        onFitModeChanged: if (Settings.fitMode !== fitMode) Settings.fitMode = fitMode
    }

    // ---------------------------------------------------------------- input
    MouseArea {
        id: mouse

        readonly property int edge: 8
        property point pressPos
        property point lastPos
        property bool moved: false
        property bool resizing: false
        // The release that ends a double-click does nothing more.
        property bool swallowRelease: false
        property real wheelAccum: 0
        property real sideAccum: 0
        // How far one wheel notch pans.
        readonly property real notch: Math.max(60, height * 0.15)
        readonly property bool nearBottom: containsMouse && mouseY > height - Math.max(110, height * 0.16)

        function edgesAt(x, y) {
            if (win.fullscreen || win.maximized)
                return 0;
            let e = 0;
            if (x < edge) e |= Qt.LeftEdge;
            if (x > width - edge) e |= Qt.RightEdge;
            if (y < edge) e |= Qt.TopEdge;
            if (y > height - edge) e |= Qt.BottomEdge;
            return e;
        }

        function cursorFor(x, y) {
            if (win.cursorHidden)
                return Qt.BlankCursor;
            const e = edgesAt(x, y);
            if ((e & Qt.LeftEdge && e & Qt.TopEdge) || (e & Qt.RightEdge && e & Qt.BottomEdge))
                return Qt.SizeFDiagCursor;
            if ((e & Qt.RightEdge && e & Qt.TopEdge) || (e & Qt.LeftEdge && e & Qt.BottomEdge))
                return Qt.SizeBDiagCursor;
            if (e & (Qt.LeftEdge | Qt.RightEdge))
                return Qt.SizeHorCursor;
            if (e & (Qt.TopEdge | Qt.BottomEdge))
                return Qt.SizeVerCursor;
            if (canvas.pannable)
                return pressed && moved ? Qt.ClosedHandCursor : Qt.OpenHandCursor;
            return Qt.ArrowCursor;
        }

        function activity() {
            win.cursorHidden = false;
            hideCursorTimer.restart();
        }

        function wheelZoom(delta, w) {
            canvas.zoomAt(Math.pow(1.0018, delta), w.x, w.y);
            win.osd(Math.round(canvas.zoomPercent) + "%");
        }

        // A mouse's sideways wheel or wheel tilt; dx > 0 is to the left.
        function sideWheel(dx, w) {
            const action = Settings.sideWheelAction;
            if ((w.modifiers & Qt.ControlModifier) || action >= 2) {
                wheelZoom(action === 3 ? dx : -dx, w);
            } else if (action === 1) {
                sideAccum += dx;
                if (Math.abs(sideAccum) >= 120) {
                    if (sideAccum < 0) viewer.next();
                    else viewer.prev();
                    sideAccum = 0;
                }
            } else if (canvas.pannable) {
                canvas.panBy(dx / 120 * notch, 0);
            }
        }

        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton | Qt.BackButton | Qt.ForwardButton
        cursorShape: cursorFor(mouseX, mouseY)

        onPressed: m => {
            activity();
            pressPos = Qt.point(m.x, m.y);
            lastPos = pressPos;
            moved = false;
            resizing = false;
            if (m.button === Qt.LeftButton) {
                const e = edgesAt(m.x, m.y);
                if (e) {
                    resizing = true;
                    win.startSystemResize(e);
                }
            }
        }
        onPositionChanged: m => {
            activity();
            if (!(m.buttons & Qt.LeftButton) || resizing)
                return;
            // Dragging moves the image, never the window: that is the drag
            // handle's job (WindowChrome.qml).
            if (!moved) {
                if (Math.hypot(m.x - pressPos.x, m.y - pressPos.y) < 6)
                    return;
                moved = true;
            }
            if (canvas.pannable)
                canvas.panBy(m.x - lastPos.x, m.y - lastPos.y);
            lastPos = Qt.point(m.x, m.y);
        }
        onReleased: m => {
            if (resizing) {
                resizing = false;
                return;
            }
            if (swallowRelease) {
                swallowRelease = false;
                return;
            }
            if (m.button === Qt.LeftButton && !moved) {
                if (Settings.clickNavigation) {
                    const step = m.x < width / 2 ? -1 : 1;
                    // Wait to see whether this click starts a double-click.
                    if (Settings.doubleClickFullscreen) {
                        clickTimer.step = step;
                        clickTimer.restart();
                    } else if (step < 0) {
                        viewer.prev();
                    } else {
                        viewer.next();
                    }
                }
            } else if (m.button === Qt.MiddleButton) {
                win.toggleFullscreen();
            } else if (m.button === Qt.RightButton) {
                win.toggleMenu();
            } else if (m.button === Qt.BackButton) {
                viewer.prev();
            } else if (m.button === Qt.ForwardButton) {
                viewer.next();
            }
        }
        onDoubleClicked: m => {
            if (m.button !== Qt.LeftButton || !Settings.doubleClickFullscreen || edgesAt(m.x, m.y))
                return;
            clickTimer.stop();
            swallowRelease = true;
            win.toggleFullscreen();
        }
        onWheel: w => {
            activity();
            // Two-finger swipes always drift sideways, so only a real wheel
            // counts as a side wheel.
            const mouseWheel = canvas.fromMouseWheel();
            if (mouseWheel && w.angleDelta.x !== 0) {
                sideWheel(w.angleDelta.x, w);
                if (w.angleDelta.y === 0)
                    return;
            }
            const dy = w.angleDelta.y !== 0 ? w.angleDelta.y : w.angleDelta.x;
            // Ctrl+wheel zooms around the pointer, whatever the wheel is set to.
            if ((w.modifiers & Qt.ControlModifier) || Settings.wheelAction === 2) {
                wheelZoom(dy, w);
                return;
            }
            if (Settings.wheelAction === 0) {
                // Scroll the image; Shift scrolls across.
                // Touchpads report pixels, wheels 120 per notch. (Since Qt 6.12
                // wheels report a few pixels on Wayland too: ignore those.)
                let px = w.pixelDelta.x, py = w.pixelDelta.y;
                if (mouseWheel || (px === 0 && py === 0)) {
                    px = mouseWheel ? 0 : w.angleDelta.x / 120 * notch; // sideWheel() had it
                    py = w.angleDelta.y / 120 * notch;
                }
                if ((w.modifiers & Qt.ShiftModifier) && px === 0) {
                    px = py;
                    py = 0;
                }
                if (canvas.pannable)
                    canvas.panBy(px, py);
                return;
            }
            // Pannable images scroll first, then page at the edge.
            if (canvas.pannable && canvas.scrollPages(-dy / 120 * 0.25)) {
                wheelAccum = 0;
                return;
            }
            wheelAccum += dy;
            if (Math.abs(wheelAccum) >= 120) {
                if (wheelAccum < 0) viewer.next();
                else viewer.prev();
                wheelAccum = 0;
            }
        }

        DropArea {
            anchors.fill: parent
            onDropped: d => {
                if (d.hasUrls && d.urls.length > 0)
                    viewer.open(d.urls[0].toString());
            }
        }
    }

    Timer {
        id: clickTimer
        property int step: 0
        interval: Qt.styleHints.mouseDoubleClickInterval
        onTriggered: if (step < 0) viewer.prev(); else viewer.next()
    }

    Timer {
        id: hideCursorTimer
        interval: 1500
        onTriggered: if (win.fullscreen && !(paneLoader.item && paneLoader.item.hovered) && !(chromeLoader.item && chromeLoader.item.hovered)) win.cursorHidden = true
    }
    onVisibilityChanged: {
        cursorHidden = false;
        hideCursorTimer.restart();
    }

    Timer {
        id: slideshowTimer
        interval: Math.max(500, Settings.slideshowSeconds * 1000)
        repeat: true
        running: win.slideshow
        onTriggered: viewer.next()
    }

    // --------------------------------------------------------- keyboard
    Item {
        id: keys
        focus: true
        anchors.fill: parent

        Keys.onPressed: e => {
            const ctrl = e.modifiers & Qt.ControlModifier;
            const shift = e.modifiers & Qt.ShiftModifier;
            const cx = win.width / 2, cy = win.height / 2;
            e.accepted = true;
            switch (e.key) {
            case Qt.Key_Right:
            case Qt.Key_PageDown:
            case Qt.Key_N:
                if (ctrl) viewer.nextContainer(); else viewer.next();
                break;
            case Qt.Key_Left:
            case Qt.Key_PageUp:
            case Qt.Key_Backspace:
            case Qt.Key_P:
                if (ctrl) viewer.prevContainer(); else viewer.prev();
                break;
            case Qt.Key_BracketRight: viewer.nextContainer(); break;
            case Qt.Key_BracketLeft: viewer.prevContainer(); break;
            case Qt.Key_Space:
                if (shift) { if (!canvas.scrollPages(-1)) viewer.prev(); }
                else if (!canvas.scrollPages(1)) viewer.next();
                break;
            case Qt.Key_Down:
                if (canvas.pannable) canvas.panBy(0, -120); else viewer.next();
                break;
            case Qt.Key_Up:
                if (canvas.pannable) canvas.panBy(0, 120); else viewer.prev();
                break;
            case Qt.Key_Home: viewer.first(); break;
            case Qt.Key_End: viewer.last(); break;
            case Qt.Key_F:
            case Qt.Key_F11:
            case Qt.Key_Return:
            case Qt.Key_Enter:
                win.toggleFullscreen();
                break;
            case Qt.Key_Escape:
                if (menuLoader.item && menuLoader.item.opened) menuLoader.item.close();
                else if (win.fullscreen) win.showNormal();
                else if (win.slideshow) win.slideshow = false;
                break;
            case Qt.Key_M:
                win.toggleMenu();
                break;
            case Qt.Key_0:
            case Qt.Key_W:
                if (ctrl && e.key === Qt.Key_W) { win.close(); break; }
                canvas.resetView();
                win.osd(win.fitModeName(canvas.fitMode));
                break;
            case Qt.Key_1:
                canvas.setZoomPercentAt(100, cx, cy);
                win.osd("100%");
                break;
            case Qt.Key_2: canvas.setZoomPercentAt(200, cx, cy); win.osd("200%"); break;
            case Qt.Key_Z: {
                const m = (canvas.fitMode + 1) % 6;
                canvas.fitMode = m;
                win.osd(win.fitModeName(m));
                break;
            }
            case Qt.Key_Plus:
            case Qt.Key_Equal:
                canvas.zoomAt(1.25, cx, cy);
                win.osd(Math.round(canvas.zoomPercent) + "%");
                break;
            case Qt.Key_Minus:
                canvas.zoomAt(0.8, cx, cy);
                win.osd(Math.round(canvas.zoomPercent) + "%");
                break;
            case Qt.Key_R:
                canvas.rotate(shift ? -1 : 1);
                break;
            case Qt.Key_L:
                canvas.rotate(-1);
                break;
            case Qt.Key_H:
                canvas.flip(true);
                break;
            case Qt.Key_V:
                canvas.flip(false);
                break;
            case Qt.Key_O:
                if (ctrl) win.openFileDialog(shift);
                else e.accepted = false;
                break;
            case Qt.Key_C:
                if (ctrl && shift) { viewer.copyPath(); win.osd("Path copied"); }
                else if (ctrl) { viewer.copyImage(); win.osd("Image copied"); }
                else e.accepted = false;
                break;
            case Qt.Key_S:
                win.slideshow = !win.slideshow;
                win.osd(win.slideshow ? "Slideshow on" : "Slideshow off");
                break;
            case Qt.Key_I:
                win.showInfo = !win.showInfo;
                break;
            case Qt.Key_F5:
                viewer.reload();
                break;
            case Qt.Key_Q:
                win.close();
                break;
            default:
                e.accepted = false;
            }
        }
    }

    // -------------------------------------------------------- overlays
    Text {
        anchors.centerIn: parent
        width: parent.width - 48
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        visible: !canvas.hasImage && !viewer.loading
        color: "#c8c8c8"
        font.pixelSize: 15
        text: viewer.errorText.length > 0 ? viewer.errorText
            : "Drop an image, folder or archive here\nCtrl+O to open · M for menu"
    }

    Text {
        id: loadingLabel
        // Only shows up if a decode takes noticeably long.
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.margins: 14
        color: "#d0d0d0"
        style: Text.Outline
        styleColor: "#80000000"
        font.pixelSize: 12
        text: "Loading…"
        // A Timer rather than an animated Behavior: running animations make
        // the render loop draw every vsync, even while nothing is visible.
        property bool armed: false
        visible: armed && viewer.loading
        Timer {
            interval: 250
            running: viewer.loading
            onRunningChanged: if (running) loadingLabel.armed = false
            onTriggered: loadingLabel.armed = true
        }
    }

    Column {
        visible: win.showInfo
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.margins: 16
        spacing: 2
        Repeater {
            model: [
                viewer.fileName,
                viewer.imageWidth + " × " + viewer.imageHeight + "   " + Math.round(canvas.zoomPercent) + "%",
                (viewer.index + 1) + " / " + viewer.count + (viewer.isArchive ? "   in " + viewer.containerName : ""),
                "decode " + viewer.decodeMs.toFixed(1) + " ms"
            ]
            Text {
                required property string modelData
                text: modelData
                color: "white"
                style: Text.Outline
                styleColor: "#a0000000"
                font.pixelSize: 13
            }
        }
    }

    Osd {
        id: osdItem
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        // Below the drag handle.
        anchors.topMargin: 64
    }

    // The pane and the menu are loaded by URL, not referenced as types: a type
    // reference would make Main.qml resolve their imports (Kirigami, QQC2, the
    // desktop style) at startup, costing ~40 ms before the first frame.
    Loader {
        id: paneLoader
        // Load the pane shortly after startup so the first frame isn't delayed.
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: win.fullscreen ? 28 : 18
        onLoaded: {
            const pane = item;
            pane.shown = Qt.binding(() => Settings.paneAlwaysVisible || mouse.nearBottom || pane.hovered);
        }
        Timer {
            running: true
            interval: 350
            onTriggered: {
                paneLoader.setSource("FloatingPane.qml", { imageViewer: viewer, imageCanvas: canvas, appWindow: win });
                chromeLoader.setSource("WindowChrome.qml", { appWindow: win, pointer: mouse });
            }
        }
    }

    Loader {
        id: chromeLoader
        anchors.fill: parent
        onLoaded: {
            item.cornerRadius = Qt.binding(() => canvas.radius);
            item.quitTone = Qt.binding(() => Settings.quitGlow);
        }
    }

    Loader {
        id: menuLoader
        anchors.fill: parent
        onLoaded: item.closed.connect(() => keys.forceActiveFocus())
    }

    Loader {
        id: dialogLoader
        active: false
        source: "OpenDialog.qml"
        onLoaded: item.viewer = viewer
    }
}
