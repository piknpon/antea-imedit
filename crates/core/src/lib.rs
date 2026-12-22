//! # imedit-core
//!
//! Núcleo de antea-imedit. Rust puro: no conoce Qt, QML ni la terminal.
//! Estado editable no destructivo: `Arc<imagen base>` + `CropRect` + `Vec<DrawCommand>`.
//!
//! * [`engine`]: fachada [`Engine`] con los casos de uso (async y por callback).
//! * [`domain`]: tipos de valor sin E/S (tamaño, formato, imagen, recorte, geometría).
//! * [`draw`]: anotaciones como comandos vectoriales ([`DrawCommand`]).
//! * [`simplify`]: reducción de puntos de los trazos a mano alzada.
//! * [`edit`]: documento editable ([`EditDoc`]) con undo/redo por operaciones.
//! * [`cancel`]: token de cancelación ([`CancelToken`]).
//! * [`sched`]: planificador rayon con prioridades; [`codec::budget`]: presupuesto de bytes.
//! * [`pool`]: buffers reutilizables acotados; [`cache`]: caché LRU de imágenes por bytes.
//! * [`codec`]: decodificación y redimensionado; [`store`]: puerto de disco ([`ImageStore`]).
//! * [`raster`]: rasterizado de anotaciones (formas y texto) al exportar.
//! * [`compose`]: composición final del documento; [`export`]: caso de uso «exportar».
//! * [`zoom`]: zoom y desplazamiento del lienzo, conversión vista↔imagen.
//! * [`error`]: [`CoreError`] y el alias [`Result`].

pub mod cache;
pub mod cancel;
pub mod codec;
pub mod compose;
pub mod domain;
pub mod draw;
pub mod edit;
pub mod engine;
pub mod error;
pub mod export;
pub mod pool;
pub mod raster;
pub mod sched;
pub mod simplify;
pub mod store;
pub mod zoom;

pub use cache::{CacheKey, CacheStats, ImageCache, LruBytes, Variant};
pub use cancel::{CancelToken, DropGuard};
pub use codec::budget::ByteBudget;
pub use codec::{ExportFormat, ResizeQuality};
pub use compose::{RenderInput, RenderOpts, render};
pub use domain::{
    Anchor, CropRect, DecodedImage, Fingerprint, Format, ImageInfo, PixelFormat, PointF, RectF, Size,
};
pub use draw::{Color, DrawCommand, StrokeStyle};
pub use edit::{Change, EditDoc, HistoryLimits};
pub use engine::{Config, Engine, MetricsSnapshot, OpenEvent, OpenStage, Request, Session};
pub use error::{CoreError, Result};
pub use export::{Encoded, ExportDeps, ExportReport, ExportRequest, encode_document, export};
pub use pool::{BoundedPool, BufferPool, PoolLimits, PoolStats, PooledBuf};
pub use raster::{Canvas, FileFontSource, FontSource, StaticFont};
pub use sched::{JobCtx, Priority, SchedStats, Scheduler};
pub use simplify::simplify;
pub use store::{BoxFuture, FsImageStore, ImageStore};
pub use zoom::{Placement, Zoom, ZoomAnchor, ZoomCommand, ZoomView};
