import QtQuick
import QtQuick.Dialogs

// Loaded on first use (Ctrl+O / menu) to keep startup lean.
Item {
    id: root
    property var viewer

    function openDialog(folder) {
        if (folder)
            folderDialog.open();
        else
            fileDialog.open();
    }

    FileDialog {
        id: fileDialog
        title: "Open image or archive"
        nameFilters: [
            "Images and archives (*.jpg *.jpeg *.png *.gif *.webp *.avif *.jxl *.heic *.heif *.bmp *.tif *.tiff *.svg *.psd *.kra *.exr *.qoi *.tga *.ico *.dng *.cr2 *.cr3 *.nef *.arw *.raf *.orf *.rw2 *.zip *.cbz *.rar *.cbr *.7z *.cb7 *.tar *.cbt)",
            "All files (*)"
        ]
        onAccepted: root.viewer.open(selectedFile.toString())
    }

    FolderDialog {
        id: folderDialog
        title: "Open folder"
        onAccepted: root.viewer.open(selectedFolder.toString())
    }
}
