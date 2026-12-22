//! `EditorCanvas`: el documento abierto, su lienzo y el puente con QML.
//!
//! Un único `QQuickItem` en Rust que:
//! * abre la imagen con la API por callback del core (cabecera → vista previa →
//!   completa) y la pinta con un nodo del grafo de escena **sin copiar píxeles**
//!   (`cpp/scene.cpp`, `src/pixels.rs`);
//! * guarda el estado del zoom (`imedit_core::Zoom`) sobre la **región visible**
//!   (la imagen entera mientras se recorta; el recorte aplicado con las demás
//!   herramientas) y publica la transformación imagen → elemento para el overlay;
//! * es dueño del `EditDoc` (recorte, anotaciones, deshacer/rehacer) y avisa a
//!   QML de cada cambio con señales finas para que el overlay no recree delegados;
//! * compone en Rust los textos ya formateados (ayuda del pie, estado, metadatos)
//!   y las confirmaciones por doble pulsación, que caducan solas;
//! * exporta y comprueba la recarga con la API por callback del core.
//!
//! Nada de decodificar, redimensionar, rasterizar ni escribir en el hilo de Qt.
//! Especificación visual: `Docs/guia/ui-spec.md`.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qcolor.h");
        type QColor = cxx_qt_lib::QColor;
        include!("cxx-qt-lib/qrectf.h");
        type QRectF = cxx_qt_lib::QRectF;
        include!("cxx-qt-lib/qimage.h");
        type QImage = cxx_qt_lib::QImage;
        include!("cxx-qt-lib/qlist.h");
        type QList_f64 = cxx_qt_lib::QList<f64>;
    }

    unsafe extern "C++Qt" {
        include!(<QtQuick/QQuickItem>);
        #[qobject]
        type QQuickItem;
    }

    unsafe extern "C++" {
        include!("scene.h");
        type QSGNode;
        type ImeditPaintData;

        #[rust_name = "init_item"]
        fn imedit_init_item(item: Pin<&mut QQuickItem>);

        /// # Safety
        /// Solo desde `updatePaintNode`: `old` es el nodo devuelto la vez
        /// anterior (o nulo) y la GUI está bloqueada mientras dura la llamada.
        #[rust_name = "update_image_node"]
        unsafe fn imedit_update_image_node(
            item: Pin<&mut QQuickItem>,
            old: *mut QSGNode,
            image: &QImage,
            image_changed: bool,
            target: &QRectF,
            source: &QRectF,
        ) -> *mut QSGNode;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[base = QQuickItem]
        // --- Entradas desde QML ---
        /// Relación de píxeles del dispositivo (`Screen.devicePixelRatio`).
        #[qproperty(f64, dpr)]
        /// Tamaño del lienzo en px de dispositivo (la vista del zoom).
        #[qproperty(i32, view_width)]
        #[qproperty(i32, view_height)]
        /// Herramienta: 0 ver · 1 recorte · 2 lápiz · 3 rectángulo · 4 elipse · 5 texto.
        #[qproperty(i32, tool)]
        #[qproperty(bool, text_editing)]
        #[qproperty(bool, crop_pending)]
        /// La relación de aspecto elegida tiene orientación (la ayuda lista `A`).
        #[qproperty(bool, aspect_orientable)]
        /// Caracteres que caben en el pie (la ayuda descarta segmentos para no cortarse).
        #[qproperty(i32, footer_chars)]
        // --- Estado del documento (QML solo lee) ---
        /// 0 vacío · 1 cargando · 2 listo · 3 error.
        #[qproperty(i32, status)]
        #[qproperty(QString, error_label)]
        #[qproperty(QString, error_text)]
        #[qproperty(QString, file_name)]
        #[qproperty(QString, file_path)]
        /// `1920×1080 · JPEG` o `1200×800 · recorte · JPEG` (`…` mientras carga).
        #[qproperty(QString, meta_label)]
        #[qproperty(i32, image_width)]
        #[qproperty(i32, image_height)]
        #[qproperty(bool, dirty)]
        /// 0 nada · 1 EDITADO · 2 EXPORTADO · 3 CAMBIÓ EN DISCO.
        #[qproperty(i32, doc_state)]
        #[qproperty(bool, can_undo)]
        #[qproperty(bool, can_redo)]
        #[qproperty(i32, revision)]
        #[qproperty(i32, command_count)]
        #[qproperty(bool, has_crop)]
        /// Recorte aplicado, en px de imagen.
        #[qproperty(f64, crop_x)]
        #[qproperty(f64, crop_y)]
        #[qproperty(f64, crop_w)]
        #[qproperty(f64, crop_h)]
        #[qproperty(bool, exporting)]
        /// El destino de exportar ya existe (comprobado fuera de la GUI con `probeDest`).
        #[qproperty(bool, dest_exists)]
        /// La comprobación de `destExists` sigue en curso.
        #[qproperty(bool, dest_checking)]
        /// Ayuda de teclas del pie (solo lo que hace algo ahora).
        #[qproperty(QString, help_label)]
        /// Aviso temporal del pie (vacío = ninguno); `message_kind` 0 informa · 1 correcto · 2 error.
        #[qproperty(QString, message)]
        #[qproperty(i32, message_kind)]
        /// Confirmación pendiente (vacía = ninguna).
        #[qproperty(QString, confirm_text)]
        /// Qué se confirma: 0 nada · 1 borrar dibujos (`X`) · 2 salir (`q`/`Esc`) · 3 recargar (`R`).
        #[qproperty(i32, confirm_kind)]
        /// El archivo cambió en disco y el aviso sigue sin atender.
        #[qproperty(bool, file_changed)]
        // --- Zoom (estado en `imedit_core::Zoom`; QML solo lee) ---
        /// Transformación imagen → elemento, en px lógicos:
        /// `p_vista = p_imagen × viewScale + (viewX, viewY)` (incluye el desplazamiento del recorte).
        #[qproperty(f64, view_scale)]
        #[qproperty(f64, view_x)]
        #[qproperty(f64, view_y)]
        /// Parte del elemento ocupada por la imagen (px lógicos): marco y recorte del overlay.
        #[qproperty(f64, shown_x)]
        #[qproperty(f64, shown_y)]
        #[qproperty(f64, shown_w)]
        #[qproperty(f64, shown_h)]
        #[qproperty(bool, zoomed)]
        #[qproperty(bool, overflow_x)]
        #[qproperty(bool, overflow_y)]
        /// «AJUSTAR» o «200 %».
        #[qproperty(QString, zoom_label)]
        /// Parte visible de la región, normalizada a 0..1 (indicadores de posición).
        #[qproperty(QRectF, zoom_view)]
        type EditorCanvas = super::EditorCanvasRust;

        /// Anotación nueva en `index`. `kind`: 0 trazo · 1 rectángulo · 2 elipse · 3 texto.
        /// `path` es un trazado SVG en px de imagen (vacío para textos); colores en
        /// `#AARRGGBB` o `transparent` (sin contorno o sin relleno).
        #[qsignal]
        fn command_inserted(
            self: Pin<&mut Self>,
            index: i32,
            kind: i32,
            path: QString,
            stroke_width: f64,
            stroke_color: QString,
            fill_color: QString,
            text: QString,
            x: f64,
            y: f64,
            size: f64,
        );
        #[qsignal]
        fn command_removed(self: Pin<&mut Self>, index: i32);
        /// La lista entera cambió: vaciar el modelo (llegan después las inserciones).
        #[qsignal]
        fn commands_reset(self: Pin<&mut Self>);

        // --- Apertura y recarga ---
        /// Abre la ruta de la línea de órdenes (si hay).
        #[qinvokable]
        fn open_args(self: Pin<&mut Self>);
        /// Ruta o URI `file://` (soltar un archivo).
        #[qinvokable]
        fn open_url(self: Pin<&mut Self>, url: &QString);
        /// Comprueba (fuera de la GUI) si el archivo cambió; se llama al activarse la ventana.
        #[qinvokable]
        fn check_reload(self: Pin<&mut Self>);
        /// `R`: recarga; con ediciones pide confirmar pulsando otra vez. `true` si recargó.
        #[qinvokable]
        fn request_reload(self: Pin<&mut Self>) -> bool;
        /// `Esc` sobre el aviso del archivo cambiado. `true` si lo había.
        #[qinvokable]
        fn ignore_file_change(self: Pin<&mut Self>) -> bool;

        // --- Confirmaciones ---
        /// `X`: borrar todos los dibujos (pide confirmar). `true` si borró.
        #[qinvokable]
        fn request_clear(self: Pin<&mut Self>) -> bool;
        /// Pedir salir por `via` (`format::QUIT_BY_*`: `q`, `Esc` al final de la cadena o cerrar
        /// la ventana): `true` si ya se puede salir. Con ediciones sin exportar pide repetir el gesto.
        #[qinvokable]
        fn request_quit(self: Pin<&mut Self>, via: i32) -> bool;
        /// `Esc`: cancela la confirmación pendiente. `true` si había una.
        #[qinvokable]
        fn cancel_confirm(self: Pin<&mut Self>) -> bool;
        /// Hay una salida pedida con `Esc` pendiente (la 2.ª `Esc` sale; las otras vías se cancelan con `Esc`).
        #[qinvokable]
        fn quit_pending(self: &Self) -> bool;

        // --- Documento (coordenadas en px lógicos del elemento; medidas en px de imagen) ---
        #[qinvokable]
        fn undo(self: Pin<&mut Self>);
        #[qinvokable]
        fn redo(self: Pin<&mut Self>);
        /// Grosor del preajuste (0 fino · 1 medio · 2 grueso), en px de imagen.
        #[qinvokable]
        fn stroke_preset(self: &Self, preset: i32) -> f64;
        /// Tamaño de texto del preajuste (0 pequeño · 1 medio · 2 grande), en px de imagen.
        #[qinvokable]
        fn text_preset(self: &Self, preset: i32) -> f64;
        /// Recorte entre dos esquinas de la vista (con la imagen entera a la vista).
        #[qinvokable]
        fn set_crop_view(self: Pin<&mut Self>, x0: f64, y0: f64, x1: f64, y1: f64);
        #[qinvokable]
        fn reset_crop(self: Pin<&mut Self>);
        /// Trazo: `points` = [x0, y0, x1, y1, …] en la vista; `width` en px de imagen.
        #[qinvokable]
        fn add_stroke(self: Pin<&mut Self>, points: &QList_f64, width: f64, color: &QColor);
        /// Forma entre dos esquinas de la vista: `kind` 1 rectángulo · 2 elipse.
        #[qinvokable]
        fn add_shape(
            self: Pin<&mut Self>,
            kind: i32,
            x0: f64,
            y0: f64,
            x1: f64,
            y1: f64,
            stroke_width: f64,
            stroke: &QColor,
            fill: &QColor,
        );
        /// Texto con la esquina superior izquierda en (x, y) de la vista; `size` em en px de imagen.
        #[qinvokable]
        fn add_text(self: Pin<&mut Self>, x: f64, y: f64, size: f64, color: &QColor, text: &QString);

        // --- Exportación ---
        /// Destino por defecto (`<nombre>-edit.<ext>` junto al original).
        #[qinvokable]
        fn default_export_path(self: &Self, ext: &QString) -> QString;
        /// ¿`path` es el archivo original?
        #[qinvokable]
        fn is_source(self: &Self, path: &QString) -> bool;
        /// Comprueba (fuera de la GUI) si `path` existe y publica `destExists`.
        /// El último destino exportado en esta sesión no cuenta (no se pregunta otra vez).
        #[qinvokable]
        fn probe_dest(self: Pin<&mut Self>, path: &QString);
        /// `format`: 0 PNG · 1 JPEG · 2 WebP. `resize_*` ≤ 0 = sin redimensionar.
        #[qinvokable]
        fn export_to(
            self: Pin<&mut Self>,
            path: &QString,
            format: i32,
            quality: i32,
            resize_w: i32,
            resize_h: i32,
            overwrite: bool,
        );
        /// Cancela la exportación en curso. `true` si había una.
        #[qinvokable]
        fn cancel_export(self: Pin<&mut Self>) -> bool;
        /// `ctrl+c`: copia el resultado (recorte y anotaciones) al portapapeles como PNG.
        /// Se compone y codifica en el core, fuera del hilo de Qt; avisa al terminar.
        #[qinvokable]
        fn copy_result(self: Pin<&mut Self>);

        // --- Zoom (px lógicos relativos al elemento; negativo = centro) ---
        #[qinvokable]
        fn zoom_step(self: Pin<&mut Self>, dir: i32);
        #[qinvokable]
        fn zoom_fit(self: Pin<&mut Self>);
        #[qinvokable]
        fn zoom_actual(self: Pin<&mut Self>);
        #[qinvokable]
        fn zoom_wheel(self: Pin<&mut Self>, angle_dy: f64, pixel_dy: f64, x: f64, y: f64);
        #[qinvokable]
        fn zoom_pinch(self: Pin<&mut Self>, scale_delta: f64, x: f64, y: f64);
        #[qinvokable]
        fn pan_pixels(self: Pin<&mut Self>, dx: f64, dy: f64);
        #[qinvokable]
        fn pan_wheel(self: Pin<&mut Self>, angle_dx: f64, angle_dy: f64);
        #[qinvokable]
        fn pan_step(self: Pin<&mut Self>, dx: i32, dy: i32);

        /// Hilo de render con la GUI bloqueada (contrato de Qt Quick).
        #[cxx_override]
        #[cxx_name = "updatePaintNode"]
        unsafe fn update_paint_node(
            self: Pin<&mut Self>,
            old: *mut QSGNode,
            data: *mut ImeditPaintData,
        ) -> *mut QSGNode;

        #[inherit]
        fn update(self: Pin<&mut Self>);
    }

    impl cxx_qt::Threading for EditorCanvas {}
    impl cxx_qt::Constructor<()> for EditorCanvas {}
}

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use cxx_qt::casting::Upcast;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QColor, QImage, QList, QRectF, QString};
use imedit_core::zoom::{PAN_STEP, PAN_WHEEL, ZOOM_WHEEL_BASE};
use imedit_core::{
    Change, Color, CoreError, CropRect, DecodedImage, DrawCommand, EditDoc, Encoded, ExportFormat,
    ExportReport, Fingerprint, Format, OpenEvent, OpenStage, PointF, RectF, Request, Session, Size,
    StrokeStyle, Zoom, ZoomAnchor, ZoomCommand, simplify,
};

use crate::engine::{engine, schedule_after};
use crate::format::{self, HelpState, TOOL_CROP};
use crate::pixels::wrap;

pub const EMPTY: i32 = 0;
pub const LOADING: i32 = 1;
pub const READY: i32 = 2;
pub const ERROR: i32 = 3;

/// Cuánto dura un aviso en el pie.
const MESSAGE_MS: u64 = 4500;
/// Cuánto espera una confirmación por doble pulsación.
const CONFIRM_MS: u64 = 3000;
/// Caja de la vista previa si aún no se conoce el tamaño del lienzo.
const FALLBACK_PREVIEW: Size = Size::new(1920, 1080);

/// Confirmación por doble pulsación pendiente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Clear,
    /// Salir, con la vía por la que se pidió (`format::QUIT_BY_*`): solo esa vía confirma.
    Quit(i32),
    Reload,
}

pub struct EditorCanvasRust {
    dpr: f64,
    view_width: i32,
    view_height: i32,
    tool: i32,
    text_editing: bool,
    crop_pending: bool,
    aspect_orientable: bool,
    footer_chars: i32,
    status: i32,
    error_label: QString,
    error_text: QString,
    file_name: QString,
    file_path: QString,
    meta_label: QString,
    image_width: i32,
    image_height: i32,
    dirty: bool,
    doc_state: i32,
    can_undo: bool,
    can_redo: bool,
    revision: i32,
    command_count: i32,
    has_crop: bool,
    crop_x: f64,
    crop_y: f64,
    crop_w: f64,
    crop_h: f64,
    exporting: bool,
    dest_exists: bool,
    dest_checking: bool,
    help_label: QString,
    message: QString,
    message_kind: i32,
    confirm_text: QString,
    confirm_kind: i32,
    file_changed: bool,
    view_scale: f64,
    view_x: f64,
    view_y: f64,
    shown_x: f64,
    shown_y: f64,
    shown_w: f64,
    shown_h: f64,
    zoomed: bool,
    overflow_x: bool,
    overflow_y: bool,
    zoom_label: QString,
    zoom_view: QRectF,

    zoom: Zoom,
    /// Región de la imagen base que muestra el zoom (entera o el recorte).
    region: CropRect,
    format: Option<Format>,
    doc: Option<EditDoc>,
    session: Option<Session>,
    preview: Option<Arc<DecodedImage>>,
    /// Lo que pinta el nodo ahora (vista previa o completa) y su `QImage` sin copia.
    shown: Option<Arc<DecodedImage>>,
    image: Option<QImage>,
    image_dirty: bool,
    request: Option<Request>,
    generation: u64,
    export_request: Option<Request>,
    export_generation: u64,
    /// Copia al portapapeles en curso (soltarla cancela).
    copy_request: Option<Request>,
    copy_generation: u64,
    exported_once: bool,
    /// Último destino exportado en esta sesión.
    last_export: Option<PathBuf>,
    dest_probe: Option<Request>,
    dest_generation: u64,
    reload_request: Option<Request>,
    /// El usuario ignoró el aviso del archivo cambiado.
    change_ignored: bool,
    message_generation: u64,
    confirm: Option<Confirm>,
    confirm_generation: u64,
}

impl cxx_qt::Constructor<()> for qobject::EditorCanvas {
    type NewArguments = ();
    type BaseArguments = ();
    type InitializeArguments = ();

    fn route_arguments(_: ()) -> ((), (), ()) {
        ((), (), ())
    }

    fn new(_: ()) -> EditorCanvasRust {
        EditorCanvasRust {
            dpr: 1.0,
            view_width: 0,
            view_height: 0,
            tool: 0,
            text_editing: false,
            crop_pending: false,
            aspect_orientable: false,
            footer_chars: 0,
            status: EMPTY,
            error_label: QString::default(),
            error_text: QString::default(),
            file_name: QString::default(),
            file_path: QString::default(),
            meta_label: QString::default(),
            image_width: 0,
            image_height: 0,
            dirty: false,
            doc_state: 0,
            can_undo: false,
            can_redo: false,
            revision: 0,
            command_count: 0,
            has_crop: false,
            crop_x: 0.0,
            crop_y: 0.0,
            crop_w: 0.0,
            crop_h: 0.0,
            exporting: false,
            dest_exists: false,
            dest_checking: false,
            help_label: QString::from(format::help_label(HelpState::default(), 0).as_str()),
            message: QString::default(),
            message_kind: 0,
            confirm_text: QString::default(),
            confirm_kind: 0,
            file_changed: false,
            view_scale: 1.0,
            view_x: 0.0,
            view_y: 0.0,
            shown_x: 0.0,
            shown_y: 0.0,
            shown_w: 0.0,
            shown_h: 0.0,
            zoomed: false,
            overflow_x: false,
            overflow_y: false,
            zoom_label: QString::from(format::zoom_label(None).as_str()),
            zoom_view: QRectF::new(0.0, 0.0, 1.0, 1.0),
            zoom: Zoom::new(),
            region: CropRect {
                x: 0,
                y: 0,
                w: 0,
                h: 0,
            },
            format: None,
            doc: None,
            session: None,
            preview: None,
            shown: None,
            image: None,
            image_dirty: false,
            request: None,
            generation: 0,
            export_request: None,
            export_generation: 0,
            copy_request: None,
            copy_generation: 0,
            exported_once: false,
            last_export: None,
            dest_probe: None,
            dest_generation: 0,
            reload_request: None,
            change_ignored: false,
            message_generation: 0,
            confirm: None,
            confirm_generation: 0,
        }
    }

    fn initialize(mut self: Pin<&mut Self>, _: ()) {
        qobject::init_item(self.as_mut().upcast_pin());
        self.as_mut()
            .on_view_width_changed(|q| q.sync_viewport())
            .release();
        self.as_mut()
            .on_view_height_changed(|q| q.sync_viewport())
            .release();
        self.as_mut().on_dpr_changed(|q| q.publish_zoom()).release();
        self.as_mut().on_tool_changed(|q| q.sync_region()).release();
        self.as_mut()
            .on_text_editing_changed(|q| q.refresh_help())
            .release();
        self.as_mut()
            .on_crop_pending_changed(|q| q.refresh_help())
            .release();
        self.as_mut()
            .on_footer_chars_changed(|q| q.refresh_help())
            .release();
        self.as_mut()
            .on_aspect_orientable_changed(|q| q.refresh_help())
            .release();
    }
}

impl qobject::EditorCanvas {
    // ------------------------------------------------------------ apertura

    pub fn open_args(self: Pin<&mut Self>) {
        if let Some(p) = crate::cli::initial_path() {
            self.open_path(p);
        }
    }

    pub fn open_url(self: Pin<&mut Self>, url: &QString) {
        let p = crate::cli::parse_open_arg(std::ffi::OsStr::new(&url.to_string()));
        self.open_path(p);
    }

    fn open_path(mut self: Pin<&mut Self>, path: PathBuf) {
        let generation = {
            let mut r = self.as_mut().rust_mut();
            r.generation += 1;
            r.request = None; // cancela la apertura anterior
            r.export_generation += 1;
            r.export_request = None;
            r.reload_request = None;
            r.copy_generation += 1;
            r.copy_request = None;
            r.generation
        };
        // Cerrar la imagen anterior libera su memoria (caché y pool).
        if let Some(old) = self.as_mut().rust_mut().session.take() {
            engine().close(old);
        }
        {
            let mut r = self.as_mut().rust_mut();
            r.doc = None;
            r.preview = None;
            r.format = None;
            r.exported_once = false;
            r.change_ignored = false;
            r.confirm = None;
            r.region = CropRect {
                x: 0,
                y: 0,
                w: 0,
                h: 0,
            };
            r.zoom.apply(ZoomCommand::SetImage(Size::new(0, 0)));
        }
        self.as_mut().set_confirm_text(QString::default());
        self.as_mut().set_file_changed(false);
        self.as_mut().set_exporting(false);
        self.as_mut().show(None);
        self.as_mut().commands_reset();
        self.as_mut().set_error_label(QString::default());
        self.as_mut().set_error_text(QString::default());
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.as_mut().set_file_name(QString::from(name.as_str()));
        self.as_mut()
            .set_file_path(QString::from(format::display_path(&path).as_str()));
        self.as_mut().set_status(LOADING);
        self.as_mut().sync_doc();
        self.as_mut().publish_zoom();

        let bounds = match (self.view_width, self.view_height) {
            (w, h) if w > 0 && h > 0 => Size::new(w.unsigned_abs(), h.unsigned_abs()),
            _ => FALLBACK_PREVIEW,
        };
        let qt = self.qt_thread();
        let req = engine().request_open(path, Some(bounds), move |ev| {
            let _ = qt.queue(move |c| c.on_open(generation, ev));
        });
        match req {
            Ok(r) => self.as_mut().rust_mut().request = Some(r),
            Err(e) => self.fail(&e),
        }
    }

    fn on_open(mut self: Pin<&mut Self>, generation: u64, ev: imedit_core::Result<OpenEvent>) {
        if generation != self.generation {
            return;
        }
        match ev {
            Ok(OpenEvent::Stage(OpenStage::Info(info))) => {
                let s = info.oriented_size;
                self.as_mut().rust_mut().format = Some(info.format);
                self.as_mut()
                    .set_image_width(i32::try_from(s.width).unwrap_or(i32::MAX));
                self.as_mut()
                    .set_image_height(i32::try_from(s.height).unwrap_or(i32::MAX));
                self.sync_region();
            }
            Ok(OpenEvent::Stage(OpenStage::Preview(img))) => {
                self.as_mut().rust_mut().preview = Some(img);
                self.pick_texture();
            }
            Ok(OpenEvent::Stage(OpenStage::Full(img))) => {
                self.as_mut().rust_mut().doc = Some(EditDoc::new(img));
                self.as_mut().set_status(READY);
                self.as_mut().sync_doc();
                self.pick_texture();
            }
            Ok(OpenEvent::Done(session)) => {
                let mut r = self.as_mut().rust_mut();
                r.session = Some(session);
                r.request = None;
            }
            Err(CoreError::Cancelled | CoreError::ShutDown) => {}
            Err(e) => self.fail(&e),
        }
    }

    fn fail(mut self: Pin<&mut Self>, e: &CoreError) {
        let (label, text) = format::error_labels(e);
        self.as_mut().rust_mut().request = None;
        self.as_mut().show(None);
        self.as_mut().set_error_label(QString::from(label));
        self.as_mut().set_error_text(QString::from(text));
        self.as_mut().set_status(ERROR);
        self.as_mut().refresh_meta();
        self.refresh_help();
    }

    pub fn check_reload(mut self: Pin<&mut Self>) {
        if self.status != READY || self.reload_request.is_some() {
            return;
        }
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let generation = self.generation;
        let qt = self.qt_thread();
        let req = engine().request_check_reload(session, move |r| {
            let _ = qt.queue(move |c| c.on_reload_checked(generation, r));
        });
        if let Ok(r) = req {
            self.as_mut().rust_mut().reload_request = Some(r);
        }
    }

    fn on_reload_checked(
        mut self: Pin<&mut Self>,
        generation: u64,
        r: imedit_core::Result<Option<Fingerprint>>,
    ) {
        if generation != self.generation {
            return;
        }
        self.as_mut().rust_mut().reload_request = None;
        match r {
            // Sin ediciones: recargar en silencio.
            Ok(Some(_)) if !self.dirty => self.reload(),
            Ok(Some(_)) => {
                if !self.change_ignored {
                    self.as_mut().set_file_changed(true);
                }
                self.sync_doc();
            }
            _ => {}
        }
    }

    fn reload(mut self: Pin<&mut Self>) {
        let Some(session) = self.as_mut().rust_mut().session.take() else {
            return;
        };
        let path = session.path.clone();
        engine().close(session);
        self.as_mut().open_path(path);
        self.notify("Recargado desde el disco", 1);
    }

    pub fn request_reload(mut self: Pin<&mut Self>) -> bool {
        if self.session.is_none() {
            return false;
        }
        if self.dirty && self.confirm != Some(Confirm::Reload) {
            self.ask(
                Confirm::Reload,
                "¿Recargar y perder la edición? R otra vez para confirmar · esc cancelar".into(),
            );
            return false;
        }
        self.as_mut().clear_confirm();
        self.reload();
        true
    }

    pub fn ignore_file_change(mut self: Pin<&mut Self>) -> bool {
        if !self.file_changed {
            return false;
        }
        self.as_mut().rust_mut().change_ignored = true;
        self.as_mut().set_file_changed(false);
        self.sync_doc();
        true
    }

    // ------------------------------------------------------------ confirmaciones

    /// Pide confirmar `kind` pulsando la misma tecla otra vez (caduca en 3 s).
    fn ask(mut self: Pin<&mut Self>, kind: Confirm, text: String) {
        let generation = {
            let mut r = self.as_mut().rust_mut();
            r.confirm = Some(kind);
            r.confirm_generation += 1;
            r.confirm_generation
        };
        // Tecla que confirma (QML cancela la confirmación con cualquier otra).
        self.as_mut().set_confirm_kind(match kind {
            Confirm::Clear => 1,
            Confirm::Quit(_) => 2,
            Confirm::Reload => 3,
        });
        self.as_mut().set_confirm_text(QString::from(text.as_str()));
        let qt = self.qt_thread();
        schedule_after(Duration::from_millis(CONFIRM_MS), move || {
            let _ = qt.queue(move |c| {
                if c.confirm_generation == generation {
                    c.clear_confirm();
                }
            });
        });
    }

    fn clear_confirm(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().confirm = None;
        self.as_mut().set_confirm_kind(0);
        self.as_mut().set_confirm_text(QString::default());
    }

    pub fn quit_pending(&self) -> bool {
        self.confirm == Some(Confirm::Quit(format::QUIT_BY_ESCAPE))
    }

    pub fn cancel_confirm(mut self: Pin<&mut Self>) -> bool {
        let had = self.confirm.is_some();
        self.as_mut().clear_confirm();
        had
    }

    pub fn request_clear(mut self: Pin<&mut Self>) -> bool {
        if self.command_count == 0 {
            return false;
        }
        if self.confirm != Some(Confirm::Clear) {
            let n = self.command_count;
            let text = if n == 1 {
                "¿Borrar el dibujo? X otra vez para confirmar · esc cancelar".to_owned()
            } else {
                format!("¿Borrar los {n} dibujos? X otra vez para confirmar · esc cancelar")
            };
            self.ask(Confirm::Clear, text);
            return false;
        }
        self.as_mut().clear_confirm();
        self.edit(|d| Ok(d.clear_commands()));
        true
    }

    pub fn request_quit(mut self: Pin<&mut Self>, via: i32) -> bool {
        if !self.dirty || self.confirm == Some(Confirm::Quit(via)) {
            return true;
        }
        self.as_mut()
            .ask(Confirm::Quit(via), format::quit_prompt(via).into());
        false
    }

    // ------------------------------------------------------------ textura

    /// Vista previa mientras se ve AJUSTADA y sin recorte (menos memoria de GPU);
    /// la completa cuando el zoom la necesita o no hay vista previa.
    fn pick_texture(self: Pin<&mut Self>) {
        let full = self.doc.as_ref().map(|d| Arc::clone(d.base()));
        let needs_full = self.zoom.view().is_some_and(|v| v.needs_full_resolution())
            || full.as_ref().is_some_and(|f| !self.region.is_full(f.size()));
        let next = match (&self.preview, full) {
            (Some(p), Some(f)) => Some(if needs_full { f } else { Arc::clone(p) }),
            (Some(p), None) => Some(Arc::clone(p)),
            (None, f) => f,
        };
        self.show(next);
    }

    fn show(mut self: Pin<&mut Self>, img: Option<Arc<DecodedImage>>) {
        let same = match (&self.shown, &img) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let qimg = img.as_ref().and_then(|i| wrap(Arc::clone(i)));
        {
            let mut r = self.as_mut().rust_mut();
            r.shown = img;
            r.image = qimg;
            r.image_dirty = true;
        }
        self.update();
    }

    // ------------------------------------------------------------ zoom y región

    fn dpr_or_one(&self) -> f64 {
        if self.dpr.is_finite() && self.dpr > 0.0 {
            self.dpr
        } else {
            1.0
        }
    }

    fn base_size(&self) -> Size {
        Size::new(
            self.image_width.max(0).unsigned_abs(),
            self.image_height.max(0).unsigned_abs(),
        )
    }

    /// Región visible: la imagen entera mientras se recorta (o sin recorte); el
    /// recorte aplicado con las demás herramientas.
    fn sync_region(mut self: Pin<&mut Self>) {
        let base = self.base_size();
        let crop = self.doc.as_ref().and_then(EditDoc::crop);
        let region = match crop {
            Some(c) if self.tool != TOOL_CROP => c,
            _ => CropRect::full(base),
        };
        if region != self.region {
            let mut r = self.as_mut().rust_mut();
            r.region = region;
            r.zoom.apply(ZoomCommand::SetImage(region.size()));
        }
        self.as_mut().refresh_meta();
        self.publish_zoom();
    }

    fn sync_viewport(mut self: Pin<&mut Self>) {
        let size = Size::new(
            self.view_width.max(0).unsigned_abs(),
            self.view_height.max(0).unsigned_abs(),
        );
        self.as_mut()
            .rust_mut()
            .zoom
            .apply(ZoomCommand::SetViewport(size));
        self.publish_zoom();
    }

    /// Publica la vista del zoom a QML, elige la textura y refresca la ayuda.
    fn publish_zoom(mut self: Pin<&mut Self>) {
        let d = self.dpr_or_one();
        let view = self.zoom.view();
        let (rx, ry) = (f64::from(self.region.x), f64::from(self.region.y));
        let (scale, x, y) = view.map_or((1.0, 0.0, 0.0), |v| (v.scale / d, v.x / d, v.y / d));
        let shown = self
            .zoom
            .placement()
            .map_or([0.0; 4], |p| p.target.map(|t| t / d));
        let (ox, oy) = self.zoom.overflow();
        self.as_mut().set_view_scale(scale);
        self.as_mut().set_view_x(x - rx * scale);
        self.as_mut().set_view_y(y - ry * scale);
        self.as_mut().set_shown_x(shown[0]);
        self.as_mut().set_shown_y(shown[1]);
        self.as_mut().set_shown_w(shown[2]);
        self.as_mut().set_shown_h(shown[3]);
        self.as_mut().set_zoomed(view.is_some_and(|v| !v.fitted));
        self.as_mut().set_overflow_x(ox);
        self.as_mut().set_overflow_y(oy);
        self.as_mut()
            .set_zoom_label(QString::from(format::zoom_label(view).as_str()));
        let src = self.zoom.placement().map_or([0.0, 0.0, 1.0, 1.0], |p| p.source);
        self.as_mut()
            .set_zoom_view(QRectF::new(src[0], src[1], src[2], src[3]));
        self.as_mut().pick_texture();
        self.as_mut().refresh_help();
        self.update();
    }

    fn zoom_apply(mut self: Pin<&mut Self>, cmd: ZoomCommand) {
        if self.as_mut().rust_mut().zoom.apply(cmd) {
            self.publish_zoom();
        }
    }

    /// Punto lógico del elemento → ancla en px de dispositivo (negativo = centro).
    fn anchor(&self, x: f64, y: f64) -> ZoomAnchor {
        let d = self.dpr_or_one();
        (x >= 0.0 && y >= 0.0).then_some((x * d, y * d))
    }

    pub fn zoom_step(self: Pin<&mut Self>, dir: i32) {
        match dir.signum() {
            1 => self.zoom_apply(ZoomCommand::ZoomIn(None)),
            -1 => self.zoom_apply(ZoomCommand::ZoomOut(None)),
            _ => {}
        }
    }

    pub fn zoom_fit(self: Pin<&mut Self>) {
        self.zoom_apply(ZoomCommand::Fit);
    }

    pub fn zoom_actual(self: Pin<&mut Self>) {
        self.zoom_apply(ZoomCommand::OneToOne(None));
    }

    pub fn zoom_wheel(self: Pin<&mut Self>, angle_dy: f64, pixel_dy: f64, x: f64, y: f64) {
        // Muesca de rueda (120 = 15°) o, sin ella, píxeles del touchpad.
        let steps = if angle_dy != 0.0 { angle_dy } else { pixel_dy } / 120.0;
        let anchor = self.anchor(x, y);
        self.zoom_apply(ZoomCommand::ZoomBy {
            factor: ZOOM_WHEEL_BASE.powf(steps),
            anchor,
        });
    }

    pub fn zoom_pinch(self: Pin<&mut Self>, scale_delta: f64, x: f64, y: f64) {
        let anchor = self.anchor(x, y);
        self.zoom_apply(ZoomCommand::ZoomBy {
            factor: scale_delta,
            anchor,
        });
    }

    pub fn pan_pixels(self: Pin<&mut Self>, dx: f64, dy: f64) {
        let d = self.dpr_or_one();
        self.zoom_apply(ZoomCommand::Pan {
            dx: dx * d,
            dy: dy * d,
        });
    }

    pub fn pan_wheel(self: Pin<&mut Self>, angle_dx: f64, angle_dy: f64) {
        self.zoom_apply(ZoomCommand::PanFraction {
            fx: -angle_dx / 120.0 * PAN_WHEEL,
            fy: -angle_dy / 120.0 * PAN_WHEEL,
        });
    }

    pub fn pan_step(self: Pin<&mut Self>, dx: i32, dy: i32) {
        self.zoom_apply(ZoomCommand::PanFraction {
            fx: f64::from(dx.signum()) * PAN_STEP,
            fy: f64::from(dy.signum()) * PAN_STEP,
        });
    }

    /// Punto lógico del elemento → píxeles de la imagen base.
    fn to_image(&self, x: f64, y: f64) -> Option<PointF> {
        let d = self.dpr_or_one();
        self.zoom.view().map(|v| {
            let p = v.view_to_image(x * d, y * d);
            PointF::new(p.x + self.region.x as f32, p.y + self.region.y as f32)
        })
    }

    // ------------------------------------------------------------ documento

    /// Aplica una operación al documento y publica el resultado.
    fn edit(mut self: Pin<&mut Self>, op: impl FnOnce(&mut EditDoc) -> imedit_core::Result<Option<Change>>) {
        let result = match self.as_mut().rust_mut().doc.as_mut() {
            Some(doc) => op(doc),
            None => return,
        };
        match result {
            Ok(Some(change)) => self.apply_change(change),
            Ok(None) => {}
            Err(e) => self.notify(&e.to_string(), 2),
        }
    }

    fn apply_change(mut self: Pin<&mut Self>, change: Change) {
        match change {
            Change::CommandInserted(i) => self.as_mut().emit_inserted(i),
            Change::CommandRemoved(i) => self
                .as_mut()
                .command_removed(i32::try_from(i).unwrap_or(i32::MAX)),
            Change::CommandsReset => {
                self.as_mut().commands_reset();
                let n = self.doc.as_ref().map_or(0, |d| d.commands().len());
                for i in 0..n {
                    self.as_mut().emit_inserted(i);
                }
            }
            Change::CropChanged => self.as_mut().sync_region(),
        }
        self.sync_doc();
    }

    fn emit_inserted(self: Pin<&mut Self>, index: usize) {
        let Some(cmd) = self.doc.as_ref().and_then(|d| d.commands().get(index)).cloned() else {
            return;
        };
        // `#AARRGGBB` (formato de Qt): el ListModel de QML guarda bien cadenas, no colores.
        let qc = |c: Color| QString::from(format!("#{:02x}{:02x}{:02x}{:02x}", c.a, c.r, c.g, c.b).as_str());
        let none = QString::from("transparent");
        let path = QString::from(format::svg_path(&cmd).as_str());
        let (kind, width, stroke, fill, text, x, y, size) = match &cmd {
            DrawCommand::Stroke { width, color, .. } => (
                format::KIND_STROKE,
                *width,
                qc(*color),
                none,
                QString::default(),
                0.0,
                0.0,
                0.0,
            ),
            DrawCommand::Rect { stroke, fill, .. } | DrawCommand::Ellipse { stroke, fill, .. } => {
                let kind = if matches!(cmd, DrawCommand::Rect { .. }) {
                    format::KIND_RECT
                } else {
                    format::KIND_ELLIPSE
                };
                let (w, s) = stroke.map_or((0.0, none.clone()), |s| (s.width, qc(s.color)));
                (
                    kind,
                    w,
                    s,
                    fill.map_or(none, qc),
                    QString::default(),
                    0.0,
                    0.0,
                    0.0,
                )
            }
            DrawCommand::Text {
                origin,
                size_px,
                color,
                text,
            } => (
                format::KIND_TEXT,
                0.0,
                qc(*color),
                none,
                QString::from(text.as_str()),
                f64::from(origin.x),
                f64::from(origin.y),
                f64::from(*size_px),
            ),
        };
        let index = i32::try_from(index).unwrap_or(i32::MAX);
        self.command_inserted(
            index,
            kind,
            path,
            f64::from(width),
            stroke,
            fill,
            text,
            x,
            y,
            size,
        );
    }

    /// Copia a las propiedades el estado del documento.
    fn sync_doc(mut self: Pin<&mut Self>) {
        let (dirty, undo, redo, rev, count, crop) =
            self.doc.as_ref().map_or((false, false, false, 0, 0, None), |d| {
                (
                    d.is_dirty(),
                    d.can_undo(),
                    d.can_redo(),
                    d.revision(),
                    d.commands().len(),
                    d.crop(),
                )
            });
        self.as_mut().set_dirty(dirty);
        self.as_mut().set_can_undo(undo);
        self.as_mut().set_can_redo(redo);
        self.as_mut()
            .set_revision(i32::try_from(rev % (i32::MAX as u64)).unwrap_or(0));
        self.as_mut()
            .set_command_count(i32::try_from(count).unwrap_or(i32::MAX));
        let c = crop.unwrap_or(CropRect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        });
        self.as_mut().set_has_crop(crop.is_some());
        self.as_mut().set_crop_x(f64::from(c.x));
        self.as_mut().set_crop_y(f64::from(c.y));
        self.as_mut().set_crop_w(f64::from(c.w));
        self.as_mut().set_crop_h(f64::from(c.h));
        let state = if self.change_ignored {
            3
        } else if dirty {
            1
        } else if self.exported_once {
            2
        } else {
            0
        };
        self.as_mut().set_doc_state(state);
        self.as_mut().refresh_meta();
        self.refresh_help();
    }

    /// `1920×1080 · JPEG`; con recorte, `1200×800 · recorte · JPEG`.
    fn refresh_meta(mut self: Pin<&mut Self>) {
        let text = match (self.status, self.format) {
            (READY | LOADING, Some(f)) => {
                let crop = self.doc.as_ref().and_then(EditDoc::crop);
                let size = crop.map_or(self.base_size(), |c| c.size());
                let cropped = if crop.is_some() { " · recorte" } else { "" };
                format!(
                    "{}{cropped} · {}",
                    format::dims_label(size),
                    f.name().to_uppercase()
                )
            }
            (LOADING, None) => "…".into(),
            _ => String::new(),
        };
        self.as_mut().set_meta_label(QString::from(text.as_str()));
    }

    fn refresh_help(mut self: Pin<&mut Self>) {
        let s = HelpState {
            ready: self.status == READY,
            tool: self.tool,
            text_editing: self.text_editing,
            crop_pending: self.crop_pending,
            aspect_orientable: self.aspect_orientable,
            has_crop: self.has_crop,
            overflow: self.overflow_x || self.overflow_y,
            zoomed: self.zoomed,
            can_undo: self.can_undo,
            can_redo: self.can_redo,
            has_drawings: self.command_count > 0,
            file_changed: self.file_changed,
        };
        let text = format::help_label(s, usize::try_from(self.footer_chars).unwrap_or(0));
        if self.help_label.to_string() != text {
            self.as_mut().set_help_label(QString::from(text.as_str()));
        }
    }

    pub fn undo(self: Pin<&mut Self>) {
        self.edit(|d| Ok(d.undo()));
    }

    pub fn redo(self: Pin<&mut Self>) {
        self.edit(|d| Ok(d.redo()));
    }

    fn short_side(&self) -> u32 {
        let s = self.base_size();
        s.width.min(s.height)
    }

    pub fn stroke_preset(&self, preset: i32) -> f64 {
        format::stroke_preset(self.short_side(), preset)
    }

    pub fn text_preset(&self, preset: i32) -> f64 {
        format::text_preset(self.short_side(), preset)
    }

    pub fn set_crop_view(self: Pin<&mut Self>, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (Some(a), Some(b)) = (self.to_image(x0, y0), self.to_image(x1, y1)) else {
            return;
        };
        let round = |p: PointF| (f64::from(p.x).round() as i64, f64::from(p.y).round() as i64);
        self.edit(move |d| {
            let crop = CropRect::from_corners(round(a), round(b), d.base_size())?;
            d.set_crop(Some(crop))
        });
    }

    pub fn reset_crop(self: Pin<&mut Self>) {
        self.edit(|d| d.set_crop(None));
    }

    pub fn add_stroke(self: Pin<&mut Self>, points: &QList<f64>, width: f64, color: &QColor) {
        let flat: Vec<f64> = points.iter().copied().collect();
        let pts: Vec<PointF> = flat
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|[x, y]| self.to_image(*x, *y))
            .collect();
        if pts.is_empty() {
            return;
        }
        // Medio píxel de pantalla, en px de imagen: lo que no se ve no se guarda.
        let px = self.zoom.view().map_or(1.0, |v| 0.5 / v.scale) as f32;
        let cmd = DrawCommand::Stroke {
            points: simplify(&pts, px.max(imedit_core::simplify::DEFAULT_EPSILON)),
            width: width as f32,
            color: to_color(color),
        };
        self.edit(move |d| d.add_command(cmd).map(Some));
    }

    pub fn add_shape(
        self: Pin<&mut Self>,
        kind: i32,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        stroke_width: f64,
        stroke: &QColor,
        fill: &QColor,
    ) {
        let (Some(a), Some(b)) = (self.to_image(x0, y0), self.to_image(x1, y1)) else {
            return;
        };
        let rect = RectF::from_points(a, b);
        let stroke = (stroke.alpha() > 0 && stroke_width > 0.0).then(|| StrokeStyle {
            width: stroke_width as f32,
            color: to_color(stroke),
        });
        let fill = (fill.alpha() > 0).then(|| to_color(fill));
        let cmd = match kind {
            1 => DrawCommand::Rect { rect, stroke, fill },
            2 => DrawCommand::Ellipse { rect, stroke, fill },
            _ => return,
        };
        self.edit(move |d| d.add_command(cmd).map(Some));
    }

    pub fn add_text(self: Pin<&mut Self>, x: f64, y: f64, size: f64, color: &QColor, text: &QString) {
        let text = text.to_string();
        if text.trim().is_empty() {
            return;
        }
        let Some(origin) = self.to_image(x, y) else { return };
        let cmd = DrawCommand::Text {
            origin,
            size_px: size as f32,
            color: to_color(color),
            text,
        };
        self.edit(move |d| d.add_command(cmd).map(Some));
    }

    // ------------------------------------------------------------ exportación

    fn source_path(&self) -> Option<&Path> {
        self.session.as_ref().map(|s| s.path.as_path())
    }

    pub fn default_export_path(&self, ext: &QString) -> QString {
        self.source_path().map_or_else(QString::default, |p| {
            QString::from(
                format::default_export_path(p, &ext.to_string())
                    .to_string_lossy()
                    .as_ref(),
            )
        })
    }

    pub fn probe_dest(mut self: Pin<&mut Self>, path: &QString) {
        let dest = PathBuf::from(path.to_string());
        let generation = {
            let mut r = self.as_mut().rust_mut();
            r.dest_generation += 1;
            r.dest_generation
        };
        self.as_mut().set_dest_exists(false);
        self.as_mut().set_dest_checking(true);
        let qt = self.qt_thread();
        let again = self.last_export.as_ref().is_some_and(|p| *p == dest);
        let req = engine().request_path_exists(dest, move |exists| {
            let _ = qt.queue(move |mut c| {
                if c.dest_generation == generation {
                    c.as_mut().set_dest_exists(exists && !again);
                    c.as_mut().set_dest_checking(false);
                }
            });
        });
        if let Ok(r) = req {
            self.as_mut().rust_mut().dest_probe = Some(r);
        } else {
            self.as_mut().set_dest_checking(false);
        }
    }

    pub fn is_source(&self, path: &QString) -> bool {
        let p = PathBuf::from(path.to_string());
        self.source_path().is_some_and(|s| s == p)
    }

    pub fn export_to(
        mut self: Pin<&mut Self>,
        path: &QString,
        format: i32,
        quality: i32,
        resize_w: i32,
        resize_h: i32,
        overwrite: bool,
    ) {
        let fmt = match format {
            0 => Ok(ExportFormat::Png),
            1 => ExportFormat::jpeg(u8::try_from(quality.clamp(1, 100)).unwrap_or(90)),
            _ => Ok(ExportFormat::WebpLossless),
        };
        let fmt = match fmt {
            Ok(f) => f,
            Err(e) => return self.notify(&e.to_string(), 2),
        };
        let resize = (resize_w > 0 && resize_h > 0)
            .then(|| Size::new(resize_w.unsigned_abs(), resize_h.unsigned_abs()));
        let dest = PathBuf::from(path.to_string());
        let generation = {
            let mut r = self.as_mut().rust_mut();
            r.export_generation += 1;
            r.export_generation
        };
        let qt = self.qt_thread();
        let req = {
            let Some(doc) = self.doc.as_ref() else { return };
            engine().request_export(
                doc,
                self.session.as_ref(),
                dest,
                fmt,
                resize,
                overwrite,
                move |r| {
                    let _ = qt.queue(move |c| c.on_exported(generation, r));
                },
            )
        };
        match req {
            Ok(r) => {
                self.as_mut().rust_mut().export_request = Some(r);
                self.as_mut().set_exporting(true);
            }
            Err(e) => self.notify(&e.to_string(), 2),
        }
    }

    pub fn cancel_export(mut self: Pin<&mut Self>) -> bool {
        if self.export_request.is_none() {
            return false;
        }
        {
            let mut r = self.as_mut().rust_mut();
            r.export_generation += 1;
            r.export_request = None; // soltarlo cancela
        }
        self.as_mut().set_exporting(false);
        true
    }

    fn on_exported(mut self: Pin<&mut Self>, generation: u64, r: imedit_core::Result<ExportReport>) {
        if generation != self.export_generation {
            return;
        }
        self.as_mut().rust_mut().export_request = None;
        match r {
            Ok(rep) => {
                {
                    let mut r = self.as_mut().rust_mut();
                    if let Some(doc) = r.doc.as_mut() {
                        doc.mark_saved();
                    }
                    r.exported_once = true;
                    r.last_export = Some(rep.path.clone());
                    r.dest_probe = None;
                }
                self.as_mut().sync_doc();
                let name = rep
                    .path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                let text = format!(
                    "Exportado: {name} · {} · {}",
                    format::dims_label(rep.size),
                    format::bytes(rep.bytes)
                );
                self.as_mut().notify(&text, 1);
            }
            Err(CoreError::Cancelled | CoreError::ShutDown) => {}
            Err(e) => self.as_mut().notify(&format!("No se pudo exportar: {e}"), 2),
        }
        // Al final: QML cierra el panel o muestra el error según el aviso ya publicado.
        self.as_mut().set_exporting(false);
    }

    // ------------------------------------------------------------ portapapeles

    pub fn copy_result(mut self: Pin<&mut Self>) {
        let generation = {
            let mut r = self.as_mut().rust_mut();
            r.copy_generation += 1;
            r.copy_request = None; // una copia nueva cancela la anterior
            r.copy_generation
        };
        let qt = self.qt_thread();
        // PNG rápido: el archivo es de paso, y comprimir al máximo tarda ~12 veces más.
        let req = {
            let Some(doc) = self.doc.as_ref() else { return };
            engine().request_encode(doc, ExportFormat::PngFast, None, move |r| {
                let _ = qt.queue(move |c| c.on_copied(generation, r));
            })
        };
        match req {
            Ok(r) => self.as_mut().rust_mut().copy_request = Some(r),
            Err(e) => self.notify(&format!("No se pudo copiar: {e}"), 2),
        }
    }

    fn on_copied(mut self: Pin<&mut Self>, generation: u64, r: imedit_core::Result<Encoded>) {
        if generation != self.copy_generation {
            return;
        }
        self.as_mut().rust_mut().copy_request = None;
        match r {
            Ok(enc) if crate::platform::copy_png(&enc.bytes) => {
                let text = format!(
                    "Copiado al portapapeles · {} · {}",
                    format::dims_label(enc.size),
                    format::bytes(enc.bytes.len() as u64)
                );
                self.notify(&text, 1);
            }
            Ok(_) => self.notify("No se pudo copiar: no hay portapapeles", 2),
            Err(CoreError::Cancelled | CoreError::ShutDown) => {}
            Err(e) => self.notify(&format!("No se pudo copiar: {e}"), 2),
        }
    }

    // ------------------------------------------------------------ avisos

    /// Aviso en el pie que caduca solo (`kind`: 0 informa, 1 correcto, 2 error).
    fn notify(mut self: Pin<&mut Self>, text: &str, kind: i32) {
        let generation = {
            let mut r = self.as_mut().rust_mut();
            r.message_generation += 1;
            r.message_generation
        };
        self.as_mut().set_message_kind(kind);
        self.as_mut().set_message(QString::from(text));
        let qt = self.qt_thread();
        schedule_after(Duration::from_millis(MESSAGE_MS), move || {
            let _ = qt.queue(move |mut c| {
                if c.message_generation == generation {
                    c.as_mut().set_message(QString::default());
                }
            });
        });
    }

    // ------------------------------------------------------------ pintado

    /// # Safety
    /// Lo llama Qt en el hilo de render con la GUI bloqueada; `old` es el nodo
    /// que devolvimos la vez anterior (Qt es su dueño).
    pub unsafe fn update_paint_node(
        mut self: Pin<&mut Self>,
        old: *mut qobject::QSGNode,
        _data: *mut qobject::ImeditPaintData,
    ) -> *mut qobject::QSGNode {
        let base = self.base_size();
        let placed = match (&self.image, self.zoom.placement()) {
            (Some(img), Some(p)) => place(
                p,
                (f64::from(img.width()), f64::from(img.height())),
                region_fraction(self.region, base),
                self.dpr,
            ),
            _ => None,
        };
        let (target, source) = placed.unwrap_or_default();
        let target = QRectF::new(target[0], target[1], target[2], target[3]);
        let source = QRectF::new(source[0], source[1], source[2], source[3]);
        let dirty = std::mem::take(&mut self.as_mut().rust_mut().image_dirty);
        let img = match (&self.image, placed) {
            (Some(img), Some(_)) => img.clone(),
            _ => QImage::default(),
        };
        // SAFETY: contrato de `updatePaintNode` (ver arriba).
        unsafe { qobject::update_image_node(self.upcast_pin(), old, &img, dirty, &target, &source) }
    }
}

fn to_color(c: &QColor) -> Color {
    let ch = |v: i32| u8::try_from(v.clamp(0, 255)).unwrap_or(255);
    Color::rgba(ch(c.red()), ch(c.green()), ch(c.blue()), ch(c.alpha()))
}

/// `[x, y, ancho, alto]`.
type Rect = [f64; 4];

/// La región visible como fracción `0..1` de la imagen base.
fn region_fraction(r: CropRect, base: Size) -> Rect {
    if base.is_empty() {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let (bw, bh) = (f64::from(base.width), f64::from(base.height));
    [
        f64::from(r.x) / bw,
        f64::from(r.y) / bh,
        f64::from(r.w) / bw,
        f64::from(r.h) / bh,
    ]
}

/// Geometría del core (`Zoom::placement` sobre la región visible: px de
/// dispositivo y fracción de la región) → rectángulos del nodo: `target` en px
/// lógicos con los bordes en la rejilla de dispositivo; `source` en píxeles de
/// la textura (vista previa o completa). Portado de antea-view. Puro.
fn place(p: imedit_core::Placement, tex: (f64, f64), region: Rect, dpr: f64) -> Option<(Rect, Rect)> {
    let (tw, th) = tex;
    let dpr = if dpr.is_finite() && dpr > 0.0 { dpr } else { 1.0 };
    let [tx, ty, w, h] = p.target;
    let (x0, y0) = (tx.round(), ty.round());
    let (x1, y1) = ((tx + w).round(), (ty + h).round());
    let [sx, sy, sw, sh] = p.source;
    if !(tw > 0.0 && th > 0.0 && x1 > x0 && y1 > y0 && sw > 0.0 && sh > 0.0) {
        return None;
    }
    let [rx, ry, rw, rh] = region;
    let target = [x0 / dpr, y0 / dpr, (x1 - x0) / dpr, (y1 - y0) / dpr];
    let source = [
        (rx + sx * rw) * tw,
        (ry + sy * rh) * th,
        sw * rw * tw,
        sh * rh * th,
    ];
    Some((target, source))
}

#[cfg(test)]
mod tests {
    use super::{place, region_fraction};
    use imedit_core::{CropRect, Placement, Size};

    #[test]
    fn place_maps_fraction_to_texture_pixels_and_logical_target() {
        let p = Placement {
            target: [0.0, 125.0, 1000.0, 750.0],
            source: [0.0, 0.0, 1.0, 1.0],
        };
        // Vista previa de 1000×750 en una pantalla con dpr 2, sin recorte.
        let (t, s) = place(p, (1000.0, 750.0), [0.0, 0.0, 1.0, 1.0], 2.0).unwrap();
        assert_eq!(t, [0.0, 62.5, 500.0, 375.0]);
        assert_eq!(s, [0.0, 0.0, 1000.0, 750.0]);
        assert!(place(p, (0.0, 750.0), [0.0, 0.0, 1.0, 1.0], 1.0).is_none());
    }

    #[test]
    fn place_offsets_source_by_the_crop() {
        let p = Placement {
            target: [0.0, 0.0, 400.0, 300.0],
            source: [0.0, 0.0, 1.0, 1.0],
        };
        // Recorte del cuarto inferior derecho de una imagen de 4000×3000 (textura completa).
        let region = region_fraction(
            CropRect {
                x: 2000,
                y: 1500,
                w: 2000,
                h: 1500,
            },
            Size::new(4000, 3000),
        );
        let (_, s) = place(p, (4000.0, 3000.0), region, 1.0).unwrap();
        assert_eq!(s, [2000.0, 1500.0, 2000.0, 1500.0]);
    }
}
