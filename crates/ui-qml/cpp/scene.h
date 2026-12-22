#pragma once
// Nodo del grafo de escena de `EditorCanvas` (ver src/canvas.rs). Portado de antea-view.
//
// La textura se crea una vez por imagen; el zoom y el desplazamiento solo
// cambian `rect`/`sourceRect` del nodo.
#include <cstdint>
#include <QtCore/QRectF>
#include <QtGui/QImage>
#include <QtQuick/QQuickItem>
#include <QtQuick/QSGNode>

// cxx no puede nombrar clases anidadas: alias plano.
using ImeditPaintData = QQuickItem::UpdatePaintNodeData;

// Marca el elemento como pintable (ItemHasContents) y pide repintado en cada
// cambio de tamaño.
void imedit_init_item(QQuickItem& item);

// Crea o actualiza el nodo de imagen. `image_changed` = recrear la textura.
// `target` en coordenadas del elemento; `source` en píxeles de la imagen.
// Devuelve nullptr (y libera `old`) si no hay nada que pintar.
// Solo desde updatePaintNode (hilo de render, GUI bloqueada).
QSGNode* imedit_update_image_node(QQuickItem& item, QSGNode* old, const QImage& image,
                                  bool image_changed, const QRectF& target, const QRectF& source);
