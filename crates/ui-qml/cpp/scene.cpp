#include "scene.h"

#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGImageNode>
#include <QtQuick/QSGTexture>

namespace {

// Raíz propia, dueña de la textura (se libera al cambiar de imagen y al
// destruir el nodo, siempre en el hilo de render).
struct ImeditNode final : QSGNode {
    QSGImageNode* image = nullptr;
    QSGTexture* texture = nullptr;

    ~ImeditNode() override
    {
        removeAllChildNodes();
        delete image;
        delete texture;
    }
};

} // namespace

void imedit_init_item(QQuickItem& item)
{
    item.setFlag(QQuickItem::ItemHasContents, true);
    QObject::connect(&item, &QQuickItem::widthChanged, &item, &QQuickItem::update);
    QObject::connect(&item, &QQuickItem::heightChanged, &item, &QQuickItem::update);
}

QSGNode* imedit_update_image_node(QQuickItem& item, QSGNode* old, const QImage& image,
                                  bool image_changed, const QRectF& target, const QRectF& source)
{
    auto* root = static_cast<ImeditNode*>(old);
    QQuickWindow* win = item.window();
    if (image.isNull() || target.isEmpty() || source.isEmpty() || win == nullptr) {
        delete root;
        return nullptr;
    }
    if (root == nullptr) {
        root = new ImeditNode;
        image_changed = true;
    }
    if (root->image == nullptr) {
        root->image = win->createImageNode();
        root->image->setOwnsTexture(false);
        root->image->setFiltering(QSGTexture::Linear);
        root->appendChildNode(root->image);
        image_changed = true;
    }
    if (image_changed || root->texture == nullptr) {
        // `image` envuelve el búfer del core sin copia; la textura se sube una
        // vez y Qt suelta su referencia al QImage tras subirla.
        QQuickWindow::CreateTextureOptions opts;
        if (!image.hasAlphaChannel()) {
            opts |= QQuickWindow::TextureIsOpaque;
        }
        QSGTexture* tex = win->createTextureFromImage(image, opts);
        if (tex == nullptr) {
            delete root;
            return nullptr;
        }
        root->image->setTexture(tex);
        delete root->texture;
        root->texture = tex;
    }
    root->image->setRect(target);
    root->image->setSourceRect(source);
    return root;
}
