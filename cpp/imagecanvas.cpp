#include "imagecanvas.h"

#include <QtGui/QImage>
#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGGeometryNode>
#include <QtQuick/QSGMaterial>
#include <QtQuick/QSGMaterialShader>
#include <QtQuick/QSGTexture>
#include <algorithm>
#include <cmath>
#include <cstring>

#include "vaimage/src/bridge/ffi.cxx.h"

namespace {

// ---------------------------------------------------------------- material

struct CanvasMaterial : QSGMaterial
{
    QSGTexture *texture = nullptr; // owned by CanvasNode
    QSGTexture *dummy = nullptr;   // owned by CanvasNode
    float radius = 0;
    float size[2] = {0, 0};
    float bg[4] = {0, 0, 0, 1};
    float row0[4] = {0, 0, 0, 0};
    float row1[4] = {0, 0, 0, 0};
    float flags[4] = {0, 0, 0, 0};

    CanvasMaterial() { setFlag(Blending, true); }
    QSGMaterialType *type() const override
    {
        static QSGMaterialType t;
        return &t;
    }
    QSGMaterialShader *createShader(QSGRendererInterface::RenderMode) const override;
    int compare(const QSGMaterial *other) const override
    {
        return this == other ? 0 : (this < other ? -1 : 1);
    }
};

struct CanvasShader : QSGMaterialShader
{
    CanvasShader()
    {
        setShaderFileName(VertexStage, QStringLiteral(":/vaimage/shaders/canvas.vert.qsb"));
        setShaderFileName(FragmentStage, QStringLiteral(":/vaimage/shaders/canvas.frag.qsb"));
    }

    bool updateUniformData(RenderState &state, QSGMaterial *newMaterial, QSGMaterial *) override
    {
        auto *m = static_cast<CanvasMaterial *>(newMaterial);
        QByteArray *buf = state.uniformData();
        Q_ASSERT(buf->size() >= 144);
        char *d = buf->data();
        if (state.isMatrixDirty()) {
            const QMatrix4x4 mtx = state.combinedMatrix();
            std::memcpy(d, mtx.constData(), 64);
        }
        if (state.isOpacityDirty()) {
            const float op = state.opacity();
            std::memcpy(d + 64, &op, 4);
        }
        std::memcpy(d + 68, &m->radius, 4);
        std::memcpy(d + 72, m->size, 8);
        std::memcpy(d + 80, m->bg, 16);
        std::memcpy(d + 96, m->row0, 16);
        std::memcpy(d + 112, m->row1, 16);
        std::memcpy(d + 128, m->flags, 16);
        return true;
    }

    void updateSampledImage(RenderState &state, int binding, QSGTexture **texture, QSGMaterial *newMaterial,
                            QSGMaterial *) override
    {
        if (binding != 1)
            return;
        auto *m = static_cast<CanvasMaterial *>(newMaterial);
        QSGTexture *t = m->texture ? m->texture : m->dummy;
        if (t)
            t->commitTextureOperations(state.rhi(), state.resourceUpdateBatch());
        *texture = t;
    }
};

QSGMaterialShader *CanvasMaterial::createShader(QSGRendererInterface::RenderMode) const
{
    return new CanvasShader;
}

/// Invisible 1x1 quad that samples the preload texture: drawing it makes the
/// renderer upload the texture (and build its mipmaps) ahead of time, while
/// it contributes nothing to the output (transparent background, no image).
struct PreloadNode : QSGGeometryNode
{
    QSGGeometry geom{QSGGeometry::defaultAttributes_Point2D(), 4};
    CanvasMaterial mat;

    explicit PreloadNode(QSGTexture *dummy)
    {
        geom.setDrawingMode(QSGGeometry::DrawTriangleStrip);
        QSGGeometry::updateRectGeometry(&geom, QRectF(0, 0, 1, 1));
        setGeometry(&geom);
        setMaterial(&mat);
        mat.dummy = dummy;
        mat.radius = 0;
        mat.size[0] = mat.size[1] = 1;
        std::fill(std::begin(mat.bg), std::end(mat.bg), 0.f); // draws nothing
    }
};

struct CanvasNode : QSGGeometryNode
{
    QSGGeometry geom{QSGGeometry::defaultAttributes_Point2D(), 4};
    CanvasMaterial mat;
    QSGTexture *tex = nullptr;
    quint64 texKey = 0;
    QSGTexture *pre = nullptr;
    quint64 preKey = 0;
    QSGTexture *dummy = nullptr;
    PreloadNode *preNode = nullptr;

    explicit CanvasNode(QQuickWindow *w)
    {
        geom.setDrawingMode(QSGGeometry::DrawTriangleStrip);
        setGeometry(&geom);
        setMaterial(&mat);
        QImage px(1, 1, QImage::Format_RGBA8888_Premultiplied);
        px.fill(Qt::transparent);
        dummy = w->createTextureFromImage(px);
        mat.dummy = dummy;
    }
    ~CanvasNode() override
    {
        // Child nodes are deleted by QSGNode (OwnedByParent) before textures go.
        delete tex;
        delete pre;
        delete dummy;
    }
    void setTexture(QSGTexture *t, quint64 key)
    {
        if (t != tex)
            delete tex;
        tex = t;
        texKey = key;
        mat.texture = t;
    }
    /// Takes ownership; nullptr clears the preload.
    void setPreload(QSGTexture *t, quint64 key)
    {
        if (pre && pre != t)
            delete pre;
        pre = t;
        preKey = t ? key : 0;
        if (t && !preNode) {
            preNode = new PreloadNode(dummy);
            preNode->setFlag(QSGNode::OwnedByParent, true);
            appendChildNode(preNode);
        }
        if (preNode) {
            preNode->mat.texture = t;
            preNode->markDirty(QSGNode::DirtyMaterial);
        }
    }
    /// The frame about to be shown was preloaded: adopt its texture.
    bool adoptPreload(quint64 key)
    {
        if (!pre || key == 0 || key != preKey)
            return false;
        QSGTexture *t = pre;
        pre = nullptr;
        setPreload(nullptr, 0);
        setTexture(t, key);
        return true;
    }
};

void dropFrame(void *p)
{
    if (p)
        (void)rust::Box<FrameHandle>::from_raw(static_cast<FrameHandle *>(p));
}

/// Texture for a frame, wrapping the Rust buffer without copying; the QImage
/// keeps its own reference to the frame until the upload has consumed it.
QSGTexture *makeTexture(QQuickWindow *w, const FrameHandle &f)
{
    auto px = f.pixels();
    auto *ref = f.clone_handle().into_raw();
    QImage img(px.data(), int(f.width()), int(f.height()), qsizetype(f.stride()),
               QImage::Format_RGBA8888_Premultiplied, dropFrame, ref);
    QSGTexture *t = w->createTextureFromImage(img, QQuickWindow::TextureHasMipmaps);
    // Mipmaps are only generated if requested before the (possibly early) upload.
    t->setFiltering(QSGTexture::Linear);
    t->setMipmapFiltering(QSGTexture::Linear);
    return t;
}

// EXIF orientation as a 2x2 matrix [a b; c d] mapping image axes to display
// axes (y down).
void exifMatrix(int o, int m[4])
{
    static const int table[9][4] = {
        {1, 0, 0, 1},   // 0 (invalid -> identity)
        {1, 0, 0, 1},   // 1 normal
        {-1, 0, 0, 1},  // 2 mirror horizontal
        {-1, 0, 0, -1}, // 3 rotate 180
        {1, 0, 0, -1},  // 4 mirror vertical
        {0, 1, 1, 0},   // 5 transpose
        {0, -1, 1, 0},  // 6 rotate 90 CW
        {0, -1, -1, 0}, // 7 transverse
        {0, 1, -1, 0},  // 8 rotate 90 CCW
    };
    std::memcpy(m, table[(o >= 1 && o <= 8) ? o : 0], sizeof(int) * 4);
}

void mul(const int a[4], const int b[4], int out[4])
{
    const int r[4] = {a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2],
                      a[2] * b[1] + a[3] * b[3]};
    std::memcpy(out, r, sizeof(r));
}

} // namespace

// ------------------------------------------------------------------ item

ImageCanvas::ImageCanvas(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents, true);
}

ImageCanvas::~ImageCanvas()
{
    releaseFrame();
    dropFrame(m_preload);
}

void ImageCanvas::setPreloadFrameId(qint64 id)
{
    if (id == m_preloadId)
        return;
    m_preloadId = id;
    dropFrame(m_preload);
    m_preload = nullptr;
    if (id > 0) {
        rust::Box<FrameHandle> h = frame_acquire(id);
        if (h->valid())
            m_preload = h.into_raw();
    }
    m_preloadDirty = true;
    update();
    Q_EMIT preloadFrameIdChanged();
}

void ImageCanvas::releaseFrame()
{
    dropFrame(m_frame);
    m_frame = nullptr;
}

bool ImageCanvas::hasImage() const
{
    return m_frame && m_frame->valid();
}

void ImageCanvas::setFrameId(qint64 id)
{
    if (id == m_frameId)
        return;
    m_frameId = id;
    releaseFrame();
    if (id > 0) {
        rust::Box<FrameHandle> h = frame_acquire(id);
        if (h->valid())
            m_frame = h.into_raw();
    }
    const int oldSrcW = m_srcW, oldSrcH = m_srcH, oldExif = m_exif;
    if (m_frame) {
        m_texW = int(m_frame->width());
        m_texH = int(m_frame->height());
        m_srcW = int(m_frame->src_width());
        m_srcH = int(m_frame->src_height());
        m_exif = m_frame->orientation();
    } else {
        m_texW = m_texH = m_srcW = m_srcH = 0;
        m_exif = 1;
    }
    m_textureDirty = true;
    m_fullRequested = false;
    const bool sameGeometry = oldSrcW == m_srcW && oldSrcH == m_srcH && oldExif == m_exif;
    if (m_resetPending || !sameGeometry) {
        m_resetPending = false;
        if (!(m_keepView && m_free)) {
            m_turns = 0;
            m_flipH = m_flipV = false;
            applyFit();
        } else {
            // Keep zoom, start at the top-left of the new image.
            const QSizeF d = displaySize() * m_zoom;
            m_pan = QPointF((d.width() - width()) / 2, (d.height() - height()) / 2);
            clampPan();
        }
    }
    Q_EMIT frameIdChanged();
    viewUpdated();
}

void ImageCanvas::newImage()
{
    m_resetPending = true;
}

void ImageCanvas::setFitMode(int mode)
{
    mode = std::clamp(mode, int(FitShrink), int(Original));
    const bool changed = mode != m_fitMode;
    m_fitMode = mode;
    applyFit();
    viewUpdated();
    if (changed)
        Q_EMIT fitModeChanged();
}

void ImageCanvas::setKeepView(bool v)
{
    if (v == m_keepView)
        return;
    m_keepView = v;
    Q_EMIT keepViewChanged();
}

void ImageCanvas::setRadius(qreal r)
{
    if (qFuzzyCompare(r, m_radius))
        return;
    m_radius = r;
    update();
    Q_EMIT radiusChanged();
}

void ImageCanvas::setBackgroundColor(const QColor &c)
{
    if (c == m_bg)
        return;
    m_bg = c;
    update();
    Q_EMIT backgroundColorChanged();
}

void ImageCanvas::setCheckerboard(bool v)
{
    if (v == m_checker)
        return;
    m_checker = v;
    update();
    Q_EMIT checkerboardChanged();
}

void ImageCanvas::setPixelated(bool v)
{
    if (v == m_pixelated)
        return;
    m_pixelated = v;
    update();
    Q_EMIT pixelatedChanged();
}

qreal ImageCanvas::dpr() const
{
    return window() ? window()->effectiveDevicePixelRatio() : 1.0;
}

void ImageCanvas::orientationMatrix(int m[4]) const
{
    int e[4];
    exifMatrix(m_exif, e);
    int r[4] = {1, 0, 0, 1};
    const int cw[4] = {0, -1, 1, 0};
    for (int i = 0; i < ((m_turns % 4) + 4) % 4; ++i)
        mul(cw, r, r);
    const int f[4] = {m_flipH ? -1 : 1, 0, 0, m_flipV ? -1 : 1};
    int t[4];
    mul(r, e, t);
    mul(f, t, m);
}

QSizeF ImageCanvas::displaySize() const
{
    int o[4];
    orientationMatrix(o);
    return o[0] == 0 ? QSizeF(m_srcH, m_srcW) : QSizeF(m_srcW, m_srcH);
}

qreal ImageCanvas::fitZoomFor(int mode) const
{
    const QSizeF d = displaySize();
    const qreal W = width(), H = height();
    if (d.isEmpty() || W <= 0 || H <= 0)
        return 1.0;
    const qreal one = 1.0 / dpr();
    const qreal fw = W / d.width(), fh = H / d.height();
    switch (mode) {
    case FitShrink:
        return std::min(one, std::min(fw, fh));
    case Fit:
        return std::min(fw, fh);
    case Fill:
        return std::max(fw, fh);
    case FitWidth:
        return fw;
    case FitHeight:
        return fh;
    default:
        return one;
    }
}

void ImageCanvas::applyFit()
{
    m_free = false;
    m_zoom = fitZoomFor(m_fitMode);
    // Overflowing images start at the top (and left, except for Fill).
    const QSizeF d = displaySize() * m_zoom;
    m_pan = QPointF(m_fitMode == Fill ? 0 : (d.width() - width()) / 2, (d.height() - height()) / 2);
    clampPan();
}

void ImageCanvas::clampPan()
{
    const QSizeF d = displaySize() * m_zoom;
    const qreal ex = std::max<qreal>(0, (d.width() - width()) / 2);
    const qreal ey = std::max<qreal>(0, (d.height() - height()) / 2);
    m_pan.setX(std::clamp(m_pan.x(), -ex, ex));
    m_pan.setY(std::clamp(m_pan.y(), -ey, ey));
}

void ImageCanvas::viewUpdated()
{
    // Ask for the full-resolution frame once the preview gets magnified.
    if (m_frame && !m_fullRequested && (m_texW < m_srcW || m_texH < m_srcH)) {
        const qreal shownDevicePx = m_zoom * dpr() * std::max(m_srcW, m_srcH);
        if (shownDevicePx > std::max(m_texW, m_texH) * 1.05) {
            m_fullRequested = true;
            Q_EMIT needFullResolution();
        }
    }
    update();
    Q_EMIT viewChanged();
}

qreal ImageCanvas::zoomPercent() const
{
    return m_zoom * dpr() * 100.0;
}

bool ImageCanvas::pannable() const
{
    const QSizeF d = displaySize() * m_zoom;
    return d.width() > width() + 0.5 || d.height() > height() + 0.5;
}

QRectF ImageCanvas::imageRect() const
{
    const QSizeF d = displaySize() * m_zoom;
    const QPointF c = QPointF(width() / 2, height() / 2) + m_pan;
    return QRectF(c.x() - d.width() / 2, c.y() - d.height() / 2, d.width(), d.height());
}

void ImageCanvas::zoomAt(qreal factor, qreal x, qreal y)
{
    setZoomPercentAt(zoomPercent() * factor, x, y);
}

void ImageCanvas::setZoomPercentAt(qreal percent, qreal x, qreal y)
{
    if (!hasImage())
        return;
    const qreal fit = fitZoomFor(Fit);
    const qreal minZ = std::min(fit, 1.0 / dpr()) * 0.25;
    const qreal maxZ = 64.0 / dpr();
    qreal z = std::clamp(percent / 100.0 / dpr(), minZ, maxZ);
    // Snap to "fit" and 100% when passing near them.
    if (std::abs(z - fit) / fit < 0.03)
        z = fit;
    const QPointF p(x, y), c(width() / 2, height() / 2);
    const QPointF q = p - c - m_pan;
    m_pan = p - c - q * (z / m_zoom);
    m_zoom = z;
    m_free = true;
    clampPan();
    viewUpdated();
}

void ImageCanvas::panBy(qreal dx, qreal dy)
{
    m_pan += QPointF(dx, dy);
    clampPan();
    viewUpdated();
}

bool ImageCanvas::scrollPages(qreal pages)
{
    const QPointF before = m_pan;
    m_pan.ry() -= pages * height() * 0.9;
    clampPan();
    if (m_pan == before)
        return false;
    viewUpdated();
    return true;
}

void ImageCanvas::resetView()
{
    m_turns = 0;
    m_flipH = m_flipV = false;
    applyFit();
    viewUpdated();
}

void ImageCanvas::rotate(int quarters)
{
    m_turns = (((m_turns + quarters) % 4) + 4) % 4;
    if (m_free) {
        m_pan = QPointF();
        clampPan();
    } else {
        applyFit();
    }
    viewUpdated();
}

void ImageCanvas::flip(bool horizontal)
{
    // Flip in display space (what the user sees).
    if (horizontal)
        m_flipH = !m_flipH;
    else
        m_flipV = !m_flipV;
    viewUpdated();
}

void ImageCanvas::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    if (newGeometry.size() == oldGeometry.size())
        return;
    if (m_free)
        clampPan();
    else
        applyFit();
    viewUpdated();
}

void ImageCanvas::itemChange(ItemChange change, const ItemChangeData &value)
{
    QQuickItem::itemChange(change, value);
    if (change == ItemDevicePixelRatioHasChanged || change == ItemSceneChange) {
        if (!m_free)
            applyFit();
        viewUpdated();
    }
}

void ImageCanvas::releaseResources()
{
    // Node (and its textures) is destroyed by the scene graph.
    m_textureDirty = true;
    m_preloadDirty = true;
}

QSGNode *ImageCanvas::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    auto *node = static_cast<CanvasNode *>(old);
    if (!node) {
        node = new CanvasNode(window());
        m_textureDirty = true;
        m_preloadDirty = true;
    }

    if (m_textureDirty) {
        m_textureDirty = false;
        if (m_frame && m_frame->valid()) {
            const quint64 key = m_frame->key();
            if (key != node->texKey && !node->adoptPreload(key))
                node->setTexture(makeTexture(window(), *m_frame), key);
        } else {
            node->setTexture(nullptr, 0);
        }
    }
    if (m_preloadDirty) {
        m_preloadDirty = false;
        const quint64 key = m_preload && m_preload->valid() ? m_preload->key() : 0;
        if (key == 0 || key == node->texKey)
            node->setPreload(nullptr, 0);
        else if (key != node->preKey)
            node->setPreload(makeTexture(window(), *m_preload), key);
    }

    const QRectF r = boundingRect();
    QSGGeometry::updateRectGeometry(&node->geom, r);

    CanvasMaterial &m = node->mat;
    m.radius = float(m_radius);
    m.size[0] = float(r.width());
    m.size[1] = float(r.height());
    const QColor bg = m_bg.toRgb();
    const float a = float(bg.alphaF());
    m.bg[0] = float(bg.redF()) * a;
    m.bg[1] = float(bg.greenF()) * a;
    m.bg[2] = float(bg.blueF()) * a;
    m.bg[3] = a;

    const bool has = node->tex && m_srcW > 0 && m_srcH > 0 && m_zoom > 0;
    m.flags[0] = has ? 1.f : 0.f;
    m.flags[1] = m_checker ? 1.f : 0.f;
    if (has) {
        int o[4];
        orientationMatrix(o);
        const qreal cx = r.width() / 2 + m_pan.x(), cy = r.height() / 2 + m_pan.y();
        const qreal sx = m_zoom * m_srcW, sy = m_zoom * m_srcH;
        // uv = O^T * (p - c) / (zoom * src) + 0.5
        m.row0[0] = float(o[0] / sx);
        m.row0[1] = float(o[2] / sx);
        m.row0[2] = float(0.5 - (o[0] * cx + o[2] * cy) / sx);
        m.row1[0] = float(o[1] / sy);
        m.row1[1] = float(o[3] / sy);
        m.row1[2] = float(0.5 - (o[1] * cx + o[3] * cy) / sy);

        const qreal devZoom = m_zoom * dpr() * (qreal(m_srcW) / std::max(1, m_texW));
        const bool nearest = m_pixelated && devZoom >= 3.0;
        node->tex->setFiltering(nearest ? QSGTexture::Nearest : QSGTexture::Linear);
        node->tex->setMipmapFiltering(nearest ? QSGTexture::None : QSGTexture::Linear);
    }
    node->markDirty(QSGNode::DirtyGeometry | QSGNode::DirtyMaterial);
    return node;
}
