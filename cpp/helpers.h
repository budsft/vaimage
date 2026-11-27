#pragma once

#include <QtGui/QImage>
#include <QtCore/QString>
#include <cstdint>
#include <memory>

#include "rust/cxx.h"

/// Result of a QImageReader decode; owns the converted QImage.
class QtDecoded
{
public:
    QImage image;
    QString errorString;
    uint32_t srcW = 0;
    uint32_t srcH = 0;

    bool ok() const { return !image.isNull(); }
    uint32_t width() const { return uint32_t(image.width()); }
    uint32_t height() const { return uint32_t(image.height()); }
    size_t stride() const { return size_t(image.bytesPerLine()); }
    bool has_alpha() const { return image.hasAlphaChannel(); }
    uint32_t source_width() const { return srcW; }
    uint32_t source_height() const { return srcH; }
    rust::Slice<const uint8_t> pixels() const
    {
        return { image.constBits(), size_t(image.sizeInBytes()) };
    }
    rust::String error() const { return rust::String(errorString.toStdString()); }
};

std::unique_ptr<QtDecoded> qt_decode(rust::Slice<const uint8_t> data, rust::Str ext, int32_t target_w,
                                     int32_t target_h, int32_t max_side);
void app_prepare();
void app_setup();
void app_quit();
void copy_image_to_clipboard(rust::Slice<const uint8_t> px, uint32_t width, uint32_t height, size_t stride,
                             bool alpha);
void copy_text_to_clipboard(rust::Str text);
