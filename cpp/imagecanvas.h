#pragma once

#include <QtCore/QPointer>
#include <QtGui/QColor>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>

struct FrameHandle; // Rust-owned frame (see src/frame.rs)

/// GPU image view. Holds one decoded frame as a mipmapped texture and maps
/// it to the item with zoom / pan / rotation / flips computed here, so view
/// changes never touch the pixels. Draws background, checkerboard, the image
/// and a rounded-corner mask in a single shader pass.
class ImageCanvas : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(qint64 frameId READ frameId WRITE setFrameId NOTIFY frameIdChanged)
    Q_PROPERTY(bool hasImage READ hasImage NOTIFY frameIdChanged)
    /// Frame likely to be shown next; its texture is uploaded ahead of time.
    Q_PROPERTY(qint64 preloadFrameId READ preloadFrameId WRITE setPreloadFrameId NOTIFY preloadFrameIdChanged)
    /// Full-size frame of an image larger than one texture (with pyramid
    /// levels); zoomed-in views draw tiles from it over the main frame.
    Q_PROPERTY(qint64 tileFrameId READ tileFrameId WRITE setTileFrameId NOTIFY tileFrameIdChanged)
    Q_PROPERTY(int fitMode READ fitMode WRITE setFitMode NOTIFY fitModeChanged)
    Q_PROPERTY(bool keepView READ keepView WRITE setKeepView NOTIFY keepViewChanged)
    Q_PROPERTY(bool freeZoom READ freeZoom NOTIFY viewChanged)
    Q_PROPERTY(qreal zoom READ zoom NOTIFY viewChanged)
    Q_PROPERTY(qreal zoomPercent READ zoomPercent NOTIFY viewChanged)
    Q_PROPERTY(bool pannable READ pannable NOTIFY viewChanged)
    Q_PROPERTY(QRectF imageRect READ imageRect NOTIFY viewChanged)
    Q_PROPERTY(int quarterTurns READ quarterTurns NOTIFY viewChanged)
    Q_PROPERTY(bool flipH READ flipH NOTIFY viewChanged)
    Q_PROPERTY(bool flipV READ flipV NOTIFY viewChanged)
    Q_PROPERTY(qreal radius READ radius WRITE setRadius NOTIFY radiusChanged)
    Q_PROPERTY(QColor backgroundColor READ backgroundColor WRITE setBackgroundColor NOTIFY backgroundColorChanged)
    Q_PROPERTY(bool checkerboard READ checkerboard WRITE setCheckerboard NOTIFY checkerboardChanged)
    Q_PROPERTY(bool pixelated READ pixelated WRITE setPixelated NOTIFY pixelatedChanged)

public:
    enum FitMode { FitShrink = 0, Fit, Fill, FitWidth, FitHeight, Original };
    Q_ENUM(FitMode)

    explicit ImageCanvas(QQuickItem *parent = nullptr);
    ~ImageCanvas() override;

    qint64 frameId() const { return m_frameId; }
    void setFrameId(qint64 id);
    bool hasImage() const;
    qint64 preloadFrameId() const { return m_preloadId; }
    void setPreloadFrameId(qint64 id);
    qint64 tileFrameId() const { return m_tileId; }
    void setTileFrameId(qint64 id);
    int fitMode() const { return m_fitMode; }
    void setFitMode(int mode);
    bool keepView() const { return m_keepView; }
    void setKeepView(bool v);
    bool freeZoom() const { return m_free; }
    qreal zoom() const { return m_zoom; }
    qreal zoomPercent() const;
    bool pannable() const;
    QRectF imageRect() const;
    int quarterTurns() const { return m_turns; }
    bool flipH() const { return m_flipH; }
    bool flipV() const { return m_flipV; }
    qreal radius() const { return m_radius; }
    void setRadius(qreal r);
    QColor backgroundColor() const { return m_bg; }
    void setBackgroundColor(const QColor &c);
    bool checkerboard() const { return m_checker; }
    void setCheckerboard(bool v);
    bool pixelated() const { return m_pixelated; }
    void setPixelated(bool v);

    /// Next frame belongs to a different image: reset the view on arrival.
    Q_INVOKABLE void newImage();
    Q_INVOKABLE void zoomAt(qreal factor, qreal x, qreal y);
    /// Set zoom in percent of device pixels (100 = 1:1).
    Q_INVOKABLE void setZoomPercentAt(qreal percent, qreal x, qreal y);
    Q_INVOKABLE void panBy(qreal dx, qreal dy);
    /// Pan vertically by `pages` viewport heights; returns false if already at the edge.
    Q_INVOKABLE bool scrollPages(qreal pages);
    Q_INVOKABLE void resetView();
    Q_INVOKABLE void rotate(int quarters);
    Q_INVOKABLE void flip(bool horizontal);
    /// Whether the wheel event being handled comes from a mouse's wheel, not
    /// from a touchpad or trackpoint. QML's WheelEvent can't tell.
    Q_INVOKABLE bool fromMouseWheel() const { return m_mouseWheel; }

Q_SIGNALS:
    void frameIdChanged();
    void preloadFrameIdChanged();
    void tileFrameIdChanged();
    void fitModeChanged();
    void keepViewChanged();
    void viewChanged();
    void radiusChanged();
    void backgroundColorChanged();
    void checkerboardChanged();
    void pixelatedChanged();
    /// The current zoom shows more detail than the preview frame has.
    void needFullResolution();

protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;
    void releaseResources() override;
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    void releaseFrame();
    void orientationMatrix(int m[4]) const;
    QSizeF displaySize() const;
    qreal fitZoomFor(int mode) const;
    qreal dpr() const;
    void applyFit();
    void clampPan();
    void viewUpdated();
    void updateTiles(QSGNode *node, bool has);

    FrameHandle *m_frame = nullptr;
    qint64 m_frameId = 0;
    FrameHandle *m_preload = nullptr;
    qint64 m_preloadId = 0;
    bool m_textureDirty = false;
    bool m_preloadDirty = false;
    FrameHandle *m_tiles = nullptr;
    qint64 m_tileId = 0;
    bool m_tilesDirty = false;
    bool m_resetPending = true;
    bool m_fullRequested = false;
    int m_texW = 0, m_texH = 0;
    int m_srcW = 0, m_srcH = 0;
    int m_exif = 1;

    int m_fitMode = FitShrink;
    bool m_keepView = false;
    bool m_free = false;
    qreal m_zoom = 1.0;
    QPointF m_pan;
    int m_turns = 0;
    bool m_flipH = false;
    bool m_flipV = false;

    qreal m_radius = 0;
    QColor m_bg = QColor(20, 20, 20);
    bool m_checker = true;
    bool m_pixelated = true;

    QPointer<QQuickWindow> m_filtered; // window whose wheel events we look at
    bool m_mouseWheel = true;
};
