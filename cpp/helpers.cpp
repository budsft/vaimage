#include "helpers.h"

#include <QtCore/QBuffer>
#include <QtCore/QCoreApplication>
#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>
#include <QtGui/QImageReader>
#include <QtQuick/QQuickWindow>
#include <algorithm>
#include <cmath>

namespace {

QImage readWith(QByteArray &bytes, const QByteArray &format, int tw, int th, int maxSide, QSize &srcSize,
                QString &err)
{
    QBuffer buf(&bytes);
    buf.open(QIODevice::ReadOnly);
    QImageReader reader(&buf, format);
    reader.setAutoTransform(true);
    reader.setAllocationLimit(0); // we bound sizes ourselves

    const bool vector = format == "svg" || format == "svgz";
    QSize sz = reader.size();
    const bool swap = reader.transformation() & QImageIOHandler::TransformationRotate90;
    QSize want;
    if (sz.isValid() && !sz.isEmpty()) {
        QSize disp = swap ? sz.transposed() : sz;
        double s = 1.0;
        if (tw > 0 && th > 0)
            s = std::min(double(tw) / disp.width(), double(th) / disp.height());
        if (vector)
            s = std::max(s, 1.0); // rasterise vectors at least at their natural size
        else
            s = std::min(s, 1.0);
        const double lim = double(maxSide) / std::max(sz.width(), sz.height());
        s = std::min(s, lim);
        if (std::abs(s - 1.0) > 1e-3 && reader.supportsOption(QImageIOHandler::ScaledSize))
            want = QSize(std::max(1, int(std::lround(sz.width() * s))), std::max(1, int(std::lround(sz.height() * s))));
        if (vector && want.isValid())
            disp = swap ? want.transposed() : want;
        srcSize = disp;
    }
    if (want.isValid())
        reader.setScaledSize(want);

    QImage img;
    if (!reader.read(&img)) {
        err = reader.errorString();
        return {};
    }
    if (!srcSize.isValid())
        srcSize = img.size();
    if (img.width() > maxSide || img.height() > maxSide)
        img = img.scaled(maxSide, maxSide, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    return img;
}

} // namespace

std::unique_ptr<QtDecoded> qt_decode(rust::Slice<const uint8_t> data, rust::Str ext, int32_t target_w,
                                     int32_t target_h, int32_t max_side)
{
    auto out = std::make_unique<QtDecoded>();
    QByteArray bytes = QByteArray::fromRawData(reinterpret_cast<const char *>(data.data()), qsizetype(data.size()));
    const QByteArray hint(ext.data(), qsizetype(ext.size()));
    QSize src;
    QString err;
    // Content sniffing first; then the extension as a hint for formats
    // without reliable magic (tga, raw variants, …).
    QImage img = readWith(bytes, QByteArray(), target_w, target_h, max_side, src, err);
    if (img.isNull() && !hint.isEmpty()) {
        src = QSize();
        img = readWith(bytes, hint, target_w, target_h, max_side, src, err);
    }
    if (img.isNull()) {
        out->errorString = err;
        return out;
    }
    out->image = img.convertToFormat(img.hasAlphaChannel() ? QImage::Format_RGBA8888_Premultiplied
                                                           : QImage::Format_RGBX8888);
    out->srcW = uint32_t(std::max(src.width(), out->image.width()));
    out->srcH = uint32_t(std::max(src.height(), out->image.height()));
    return out;
}

void app_prepare()
{
    // Rounded, frameless window needs a translucent surface.
    QQuickWindow::setDefaultAlphaBuffer(true);
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
        qputenv("QT_QUICK_CONTROLS_STYLE", "org.kde.desktop");
}

void app_setup()
{
    QCoreApplication::setApplicationName(QStringLiteral("vaimage"));
    QCoreApplication::setOrganizationName(QStringLiteral("vaimage"));
    QGuiApplication::setApplicationDisplayName(QStringLiteral("vaimage"));
    QGuiApplication::setDesktopFileName(QStringLiteral("vaimage"));
}

void app_quit()
{
    QCoreApplication::exit(0);
}

void copy_image_to_clipboard(rust::Slice<const uint8_t> px, uint32_t width, uint32_t height, size_t stride, bool alpha)
{
    QImage img(px.data(), int(width), int(height), qsizetype(stride),
               alpha ? QImage::Format_RGBA8888_Premultiplied : QImage::Format_RGBX8888);
    QGuiApplication::clipboard()->setImage(img.copy());
}

void copy_text_to_clipboard(rust::Str text)
{
    QGuiApplication::clipboard()->setText(QString::fromUtf8(text.data(), qsizetype(text.size())));
}
