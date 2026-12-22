//! Fachada del núcleo: los casos de uso que consumen la CLI y la UI por igual.
//!
//! * API **async** (la CLI pone su propio runtime): [`Engine::open`],
//!   [`Engine::export`], [`Engine::encode`], [`Engine::check_reload`], [`Engine::close`], [`Engine::shutdown`].
//! * API **por callback** (para Qt, sin runtime propio): [`Engine::request_open`] y
//!   [`Engine::request_export`] corren en un runtime interno de un hilo
//!   (`imedit-rt`, perezoso). Soltar el [`Request`] cancela; el callback recibe
//!   siempre un final (resultado, `Cancelled` o `ShutDown`).
//! * Abrir otra imagen cancela la apertura anterior.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use crate::cache::{CacheStats, ImageCache, LruBytes};
use crate::cancel::{CancelToken, DropGuard};
use crate::codec::{ByteBudget, DecodeLimits, ExportFormat};
use crate::compose::RenderInput;
use crate::domain::{DecodedImage, Fingerprint, ImageInfo, Size};
use crate::edit::EditDoc;
use crate::error::{CoreError, Result};
use crate::export::{Encoded, ExportDeps, ExportReport, ExportRequest, encode_document, export};
use crate::pool::{BoundedPool, BufferPool, PoolLimits, PoolStats};
use crate::raster::{FileFontSource, FontSource};
use crate::sched::{Priority, SchedStats, Scheduler};
use crate::store::{FsImageStore, ImageStore};

/// Configuración del motor.
#[derive(Debug, Clone)]
pub struct Config {
    /// Hilos de trabajo (rayon).
    pub workers: usize,
    /// Capacidad de la caché de imágenes, en bytes.
    pub cache_bytes: usize,
    pub pool: PoolLimits,
    /// Bytes de píxeles que pueden estar decodificándose a la vez.
    pub decode_budget_bytes: u64,
    /// Máximo que puede reservar una sola decodificación.
    pub max_decode_bytes: u64,
    /// Lado máximo aceptado al decodificar.
    pub max_side: u32,
    /// Fuente TTF/OTF para las anotaciones de texto.
    pub font_path: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            workers: Scheduler::default_workers(),
            cache_bytes: 512 << 20,
            pool: PoolLimits::default(),
            decode_budget_bytes: crate::codec::budget::DEFAULT_BUDGET_BYTES,
            max_decode_bytes: 1 << 30,
            max_side: 65_535,
            font_path: None,
        }
    }
}

/// Etapas de una apertura, en este orden (la vista previa solo si se pidió).
#[derive(Debug, Clone)]
pub enum OpenStage {
    Info(ImageInfo),
    Preview(Arc<DecodedImage>),
    Full(Arc<DecodedImage>),
}

/// Evento de [`Engine::request_open`]: una etapa, o el final con la sesión.
#[derive(Debug, Clone)]
pub enum OpenEvent {
    Stage(OpenStage),
    Done(Session),
}

/// Imagen abierta: ruta canónica, huella al abrir y token de su carga.
#[derive(Debug, Clone)]
pub struct Session {
    pub path: PathBuf,
    pub info: ImageInfo,
    pub fingerprint: Fingerprint,
    token: CancelToken,
}

/// Estadísticas de todo el motor (para `imedit bench` y los informes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricsSnapshot {
    pub sched: SchedStats,
    pub pool: PoolStats,
    pub cache: CacheStats,
    pub decode_budget_in_use: u64,
}

/// Petición en curso de la API por callback. Soltarla cancela.
#[derive(Debug)]
#[must_use = "soltar el Request cancela la operación"]
pub struct Request {
    _guard: DropGuard,
}

impl Request {
    /// Deja la operación corriendo aunque se suelte el `Request`.
    pub fn detach(self) {
        let Request { _guard } = self;
        drop(_guard.disarm());
    }
}

pub struct Engine {
    sched: Arc<Scheduler>,
    pool: Arc<dyn BufferPool>,
    cache: Arc<dyn ImageCache>,
    store: Arc<dyn ImageStore>,
    fonts: Option<Arc<dyn FontSource>>,
    budget: Arc<ByteBudget>,
    current: Mutex<CancelToken>,
    runtime: OnceLock<tokio::runtime::Runtime>,
}

impl fmt::Debug for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engine")
            .field("metrics", &self.metrics())
            .finish()
    }
}

impl Engine {
    pub fn new(config: Config) -> Self {
        let sched = Arc::new(Scheduler::new(config.workers));
        let pool: Arc<dyn BufferPool> = Arc::new(BoundedPool::new(config.pool));
        let cache: Arc<dyn ImageCache> = Arc::new(LruBytes::new(config.cache_bytes));
        let budget = ByteBudget::new(config.decode_budget_bytes);
        let limits = DecodeLimits {
            max_bytes: config.max_decode_bytes,
            max_side: config.max_side,
            budget: Some(Arc::clone(&budget)),
        };
        let store: Arc<dyn ImageStore> = Arc::new(FsImageStore::new(
            Arc::clone(&sched),
            Arc::clone(&cache),
            Arc::clone(&pool),
            limits,
        ));
        let fonts = config
            .font_path
            .map(|p| Arc::new(FileFontSource::new(p)) as Arc<dyn FontSource>);
        Self::with_parts(sched, pool, cache, store, fonts, budget)
    }

    /// Sustituye la fuente de los textos anotados (p. ej. la de la interfaz, resuelta por el adaptador).
    #[must_use]
    pub fn with_font_source(mut self, fonts: Arc<dyn FontSource>) -> Self {
        self.fonts = Some(fonts);
        self
    }

    /// Construcción con puertos inyectados (tests, adaptadores alternativos).
    pub fn with_parts(
        sched: Arc<Scheduler>,
        pool: Arc<dyn BufferPool>,
        cache: Arc<dyn ImageCache>,
        store: Arc<dyn ImageStore>,
        fonts: Option<Arc<dyn FontSource>>,
        budget: Arc<ByteBudget>,
    ) -> Self {
        Self {
            sched,
            pool,
            cache,
            store,
            fonts,
            budget,
            current: Mutex::new(CancelToken::new()),
            runtime: OnceLock::new(),
        }
    }

    fn current(&self) -> MutexGuard<'_, CancelToken> {
        self.current.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Solo la cabecera (formato, dimensiones, orientación) y la huella: no decodifica.
    pub async fn info(&self, path: &Path) -> Result<(ImageInfo, Fingerprint)> {
        self.store.info(path).await
    }

    /// Abre `path`: cabecera → vista previa (si `preview` trae la caja) → completa.
    /// `on_stage` recibe cada etapa en cuanto está lista. Cancela la apertura anterior.
    pub async fn open(
        &self,
        path: &Path,
        preview: Option<Size>,
        mut on_stage: impl FnMut(OpenStage) + Send,
    ) -> Result<(Session, Arc<DecodedImage>)> {
        if self.sched.is_shut_down() {
            return Err(CoreError::ShutDown);
        }
        let token = CancelToken::new();
        std::mem::replace(&mut *self.current(), token.clone()).cancel();

        let path = tokio::fs::canonicalize(path)
            .await
            .map_err(|e| CoreError::io(path, &e))?;
        let (info, fingerprint) = self.store.info(&path).await?;
        token.check()?;
        on_stage(OpenStage::Info(info.clone()));
        if let Some(bounds) = preview {
            let img = self
                .store
                .preview(&path, bounds, Priority::Visible, token.clone())
                .await?;
            token.check()?;
            on_stage(OpenStage::Preview(img));
        }
        let full = self.store.full(&path, Priority::Visible, token.clone()).await?;
        token.check()?;
        on_stage(OpenStage::Full(Arc::clone(&full)));
        let session = Session {
            path,
            info,
            fingerprint,
            token,
        };
        Ok((session, full))
    }

    /// Exporta el documento. `session` (si hay) protege el original de sobrescrituras.
    pub async fn export(
        &self,
        doc: &EditDoc,
        session: Option<&Session>,
        dest: &Path,
        format: ExportFormat,
        resize: Option<Size>,
        overwrite: bool,
    ) -> Result<ExportReport> {
        let req = ExportRequest {
            input: doc.snapshot(),
            dest: dest.to_path_buf(),
            format,
            resize,
            source: session.map(|s| s.path.clone()),
            overwrite,
        };
        self.export_request(req, CancelToken::new()).await
    }

    /// Compone y codifica el documento en memoria, sin escribir a disco (portapapeles).
    pub async fn encode(&self, doc: &EditDoc, format: ExportFormat, resize: Option<Size>) -> Result<Encoded> {
        self.encode_request(doc.snapshot(), format, resize, CancelToken::new())
            .await
    }

    async fn encode_request(
        &self,
        input: RenderInput,
        format: ExportFormat,
        resize: Option<Size>,
        token: CancelToken,
    ) -> Result<Encoded> {
        if self.sched.is_shut_down() {
            return Err(CoreError::ShutDown);
        }
        encode_document(self.export_deps(), input, format, resize, token).await
    }

    fn export_deps(&self) -> ExportDeps<'_> {
        ExportDeps {
            sched: &self.sched,
            store: self.store.as_ref(),
            pool: &self.pool,
            fonts: self.fonts.as_deref(),
        }
    }

    async fn export_request(&self, req: ExportRequest, token: CancelToken) -> Result<ExportReport> {
        if self.sched.is_shut_down() {
            return Err(CoreError::ShutDown);
        }
        export(self.export_deps(), req, token).await
    }

    /// `Some(nueva huella)` si el archivo cambió desde que se abrió.
    pub async fn check_reload(&self, session: &Session) -> Result<Option<Fingerprint>> {
        let now = self.store.fingerprint(&session.path).await?;
        Ok((now != session.fingerprint).then_some(now))
    }

    /// Olvida lo cacheado de la sesión (antes de reabrir un archivo que cambió).
    pub fn invalidate(&self, session: &Session) {
        self.store.invalidate(&session.path);
    }

    /// Cierra la imagen: cancela lo pendiente, la saca de la caché y vacía el pool.
    /// Consume la sesión: tras cerrarla no se puede volver a usar.
    pub fn close(&self, session: Session) {
        let Session { path, token, .. } = session;
        token.cancel();
        self.store.invalidate(&path);
        self.pool.trim();
    }

    /// Cierra el motor: rechaza trabajo nuevo y espera (hasta `timeout`) al que
    /// está en curso. `true` si terminó a tiempo.
    pub async fn shutdown(&self, timeout: Duration) -> bool {
        self.current().cancel();
        self.sched.shutdown(timeout).await
    }

    /// Versión síncrona de [`Engine::shutdown`] para la UI (fuera de cualquier runtime).
    pub fn shutdown_blocking(&self, timeout: Duration) -> bool {
        self.current().cancel();
        self.sched.begin_shutdown();
        let wait = self.sched.wait_idle(timeout);
        match self.runtime.get() {
            Some(rt) => rt.block_on(wait),
            None => tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .map(|rt| rt.block_on(wait))
                .unwrap_or(false),
        }
    }

    pub fn metrics(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            sched: self.sched.stats(),
            pool: self.pool.stats(),
            cache: self.cache.stats(),
            decode_budget_in_use: self.budget.in_use(),
        }
    }

    // ---- API por callback (Qt) -------------------------------------------------

    fn runtime(&self) -> Result<&tokio::runtime::Runtime> {
        if let Some(rt) = self.runtime.get() {
            return Ok(rt);
        }
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("imedit-rt")
            .enable_time()
            .build()
            .map_err(|e| CoreError::Internal(format!("runtime interno: {e}")))?;
        Ok(self.runtime.get_or_init(|| rt))
    }

    /// Como [`Engine::open`], llamando a `cb` con cada etapa y, al final, con
    /// `OpenEvent::Done(sesión)` (terminado) o con el error (`Cancelled` si se soltó el `Request`).
    pub fn request_open<F>(
        self: &Arc<Self>,
        path: PathBuf,
        preview: Option<Size>,
        mut cb: F,
    ) -> Result<Request>
    where
        F: FnMut(Result<OpenEvent>) + Send + 'static,
    {
        let token = CancelToken::new();
        let engine = Arc::clone(self);
        let t = token.clone();
        self.runtime()?.spawn(async move {
            let open = engine.open(&path, preview, |stage| cb(Ok(OpenEvent::Stage(stage))));
            let result = tokio::select! {
                r = open => r.map(|(session, _)| session),
                () = t.cancelled() => Err(CoreError::Cancelled),
            };
            cb(result.map(OpenEvent::Done));
        });
        Ok(Request {
            _guard: token.drop_guard(),
        })
    }

    /// `cb(true)` si `path` existe (un `stat` en el runtime interno, fuera de la GUI).
    /// Para avisar antes de sobrescribir un destino al exportar.
    pub fn request_path_exists<F>(self: &Arc<Self>, path: PathBuf, cb: F) -> Result<Request>
    where
        F: FnOnce(bool) + Send + 'static,
    {
        let token = CancelToken::new();
        let t = token.clone();
        self.runtime()?.spawn(async move {
            let exists = tokio::select! {
                r = tokio::fs::try_exists(&path) => r.unwrap_or(false),
                () = t.cancelled() => return,
            };
            cb(exists);
        });
        Ok(Request {
            _guard: token.drop_guard(),
        })
    }

    /// Como [`Engine::check_reload`], llamando a `cb` una vez: `Some(huella)` si el
    /// archivo cambió desde que se abrió (un `stat`, fuera del hilo de la GUI).
    pub fn request_check_reload<F>(self: &Arc<Self>, session: &Session, cb: F) -> Result<Request>
    where
        F: FnOnce(Result<Option<Fingerprint>>) + Send + 'static,
    {
        let session = session.clone();
        let token = CancelToken::new();
        let engine = Arc::clone(self);
        let t = token.clone();
        self.runtime()?.spawn(async move {
            let r = tokio::select! {
                r = engine.check_reload(&session) => r,
                () = t.cancelled() => Err(CoreError::Cancelled),
            };
            cb(r);
        });
        Ok(Request {
            _guard: token.drop_guard(),
        })
    }

    /// Como [`Engine::export`], llamando a `cb` una vez con el resultado.
    #[allow(clippy::too_many_arguments)]
    pub fn request_export<F>(
        self: &Arc<Self>,
        doc: &EditDoc,
        session: Option<&Session>,
        dest: PathBuf,
        format: ExportFormat,
        resize: Option<Size>,
        overwrite: bool,
        cb: F,
    ) -> Result<Request>
    where
        F: FnOnce(Result<ExportReport>) + Send + 'static,
    {
        let req = ExportRequest {
            input: doc.snapshot(),
            dest,
            format,
            resize,
            source: session.map(|s| s.path.clone()),
            overwrite,
        };
        let token = CancelToken::new();
        let engine = Arc::clone(self);
        let t = token.clone();
        self.runtime()?.spawn(async move {
            cb(engine.export_request(req, t).await);
        });
        Ok(Request {
            _guard: token.drop_guard(),
        })
    }

    /// Como [`Engine::encode`], llamando a `cb` una vez con el resultado (o `Cancelled`
    /// si se soltó el `Request`). Para copiar al portapapeles sin tocar el hilo de Qt.
    pub fn request_encode<F>(
        self: &Arc<Self>,
        doc: &EditDoc,
        format: ExportFormat,
        resize: Option<Size>,
        cb: F,
    ) -> Result<Request>
    where
        F: FnOnce(Result<Encoded>) + Send + 'static,
    {
        let input = doc.snapshot();
        let token = CancelToken::new();
        let engine = Arc::clone(self);
        let t = token.clone();
        self.runtime()?.spawn(async move {
            cb(engine.encode_request(input, format, resize, t).await);
        });
        Ok(Request {
            _guard: token.drop_guard(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{PointF, RectF};
    use crate::draw::{Color, DrawCommand};
    use image::{ImageEncoder, Rgb, RgbImage};
    use std::sync::mpsc;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = RgbImage::from_fn(w, h, |x, y| Rgb([x as u8, y as u8, 3]));
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    fn engine() -> Engine {
        Engine::new(Config {
            workers: 2,
            ..Config::default()
        })
    }

    fn write(dir: &tempfile::TempDir, name: &str, w: u32, h: u32) -> PathBuf {
        let p = dir.path().join(name);
        std::fs::write(&p, png(w, h)).unwrap();
        p
    }

    #[tokio::test]
    async fn open_reports_stages_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 400, 300);
        let e = engine();
        let mut stages = Vec::new();
        let (session, full) = e
            .open(&a, Some(Size::new(100, 100)), |s| {
                stages.push(match s {
                    OpenStage::Info(i) => format!("info {}x{}", i.size.width, i.size.height),
                    OpenStage::Preview(p) => format!("preview {}x{}", p.size().width, p.size().height),
                    OpenStage::Full(f) => format!("full {}x{}", f.size().width, f.size().height),
                })
            })
            .await
            .unwrap();
        assert_eq!(stages, ["info 400x300", "preview 100x75", "full 400x300"]);
        assert_eq!(full.size(), Size::new(400, 300));
        assert_eq!(session.path, std::fs::canonicalize(&a).unwrap());
    }

    #[tokio::test]
    async fn opening_b_cancels_a_before_it_decodes() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 512, 512);
        let b = write(&dir, "b.png", 64, 64);
        let e = engine();
        let (ra, rb) = tokio::join!(e.open(&a, None, |_| {}), e.open(&b, None, |_| {}));
        assert_eq!(ra.unwrap_err(), CoreError::Cancelled);
        assert_eq!(rb.unwrap().1.size(), Size::new(64, 64));
        assert_eq!(e.metrics().sched.executed, 1, "solo se decodificó B");
    }

    #[tokio::test]
    async fn export_edit_and_close_releases_memory() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 200, 100);
        let e = engine();
        let (session, full) = e.open(&a, None, |_| {}).await.unwrap();
        let mut doc = EditDoc::new(full);
        doc.add_command(DrawCommand::Rect {
            rect: RectF::new(10.0, 10.0, 50.0, 20.0),
            stroke: None,
            fill: Some(Color::rgb(255, 0, 0)),
        })
        .unwrap();
        let out = dir.path().join("a-edit.webp");
        let rep = e
            .export(
                &doc,
                Some(&session),
                &out,
                ExportFormat::WebpLossless,
                None,
                false,
            )
            .await
            .unwrap();
        assert_eq!(rep.size, Size::new(200, 100));
        // Sobrescribir el original sin permiso: error.
        assert!(
            e.export(&doc, Some(&session), &a, ExportFormat::Png, None, false)
                .await
                .is_err()
        );
        drop(doc);
        e.close(session);
        let m = e.metrics();
        assert_eq!(m.pool.retained_bytes, 0);
        assert_eq!(m.cache.entries, 0);
        assert_eq!(m.decode_budget_in_use, 0);
    }

    #[tokio::test]
    async fn check_reload_detects_changes() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 20, 20);
        let e = engine();
        let (session, _) = e.open(&a, None, |_| {}).await.unwrap();
        assert_eq!(e.check_reload(&session).await.unwrap(), None);
        std::fs::write(&a, png(30, 20)).unwrap();
        assert!(e.check_reload(&session).await.unwrap().is_some());
        e.invalidate(&session);
        let (_, full) = e.open(&a, None, |_| {}).await.unwrap();
        assert_eq!(full.size(), Size::new(30, 20));
    }

    #[tokio::test]
    async fn shutdown_with_work_in_flight_finishes_in_time() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 1024, 1024);
        let e = Arc::new(engine());
        let e2 = Arc::clone(&e);
        let pending = tokio::spawn(async move { e2.open(&a, None, |_| {}).await.map(|_| ()) });
        tokio::task::yield_now().await;
        assert!(e.shutdown(Duration::from_secs(5)).await);
        assert!(matches!(
            pending.await.unwrap(),
            Ok(()) | Err(CoreError::Cancelled | CoreError::ShutDown)
        ));
        assert!(matches!(
            e.open(Path::new("/x"), None, |_| {}).await,
            Err(CoreError::ShutDown)
        ));
    }

    #[test]
    fn callback_api_runs_without_caller_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 300, 200);
        let e = Arc::new(engine());
        let (tx, rx) = mpsc::channel();
        let req = e
            .request_open(a, Some(Size::new(50, 50)), move |ev| {
                let label = match ev {
                    Ok(OpenEvent::Stage(OpenStage::Info(_))) => "info",
                    Ok(OpenEvent::Stage(OpenStage::Preview(_))) => "preview",
                    Ok(OpenEvent::Stage(OpenStage::Full(_))) => "full",
                    Ok(OpenEvent::Done(_)) => "fin",
                    Err(_) => "error",
                };
                tx.send(label).unwrap();
            })
            .unwrap();
        let got: Vec<_> = rx.iter().take(4).collect();
        assert_eq!(got, ["info", "preview", "full", "fin"]);
        drop(req);
        assert!(e.shutdown_blocking(Duration::from_secs(5)));
    }

    #[test]
    fn dropping_the_request_cancels_with_a_final_callback() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 2048, 2048);
        let e = Arc::new(Engine::new(Config {
            workers: 1,
            ..Config::default()
        }));
        let (tx, rx) = mpsc::channel();
        let req = e
            .request_open(a, None, move |ev| {
                tx.send(ev.map(|e| matches!(e, OpenEvent::Stage(_)))).unwrap();
            })
            .unwrap();
        drop(req);
        // El último evento es siempre un final: terminado o cancelado.
        let last = rx.iter().last().expect("al menos un evento final");
        assert!(matches!(last, Ok(false) | Err(CoreError::Cancelled)), "{last:?}");
        assert!(e.shutdown_blocking(Duration::from_secs(5)));
    }

    #[test]
    fn request_path_exists_reports() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 4, 4);
        let e = Arc::new(engine());
        let (tx, rx) = mpsc::channel();
        let tx2 = tx.clone();
        e.request_path_exists(a, move |b| tx.send(b).unwrap())
            .unwrap()
            .detach();
        e.request_path_exists(dir.path().join("no.png"), move |b| tx2.send(b).unwrap())
            .unwrap()
            .detach();
        let mut got = [
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        ];
        got.sort();
        assert_eq!(got, [false, true]);
        assert!(e.shutdown_blocking(Duration::from_secs(5)));
    }

    #[test]
    fn request_check_reload_reports_change() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.png", 20, 20);
        let e = Arc::new(engine());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (session, _) = rt.block_on(e.open(&a, None, |_| {})).unwrap();
        std::fs::write(&a, png(30, 20)).unwrap();
        let (tx, rx) = mpsc::channel();
        e.request_check_reload(&session, move |r| tx.send(r).unwrap())
            .unwrap()
            .detach();
        let changed = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert!(changed.is_some());
        assert!(e.shutdown_blocking(Duration::from_secs(5)));
    }

    #[test]
    fn request_export_reports_once() {
        let dir = tempfile::tempdir().unwrap();
        let e = Arc::new(engine());
        let base =
            Arc::new(DecodedImage::new(Size::new(8, 8), crate::PixelFormat::Rgb8, vec![9; 192]).unwrap());
        let mut doc = EditDoc::new(base);
        doc.add_command(DrawCommand::Stroke {
            points: vec![PointF::new(1.0, 1.0), PointF::new(6.0, 6.0)],
            width: 2.0,
            color: Color::BLACK,
        })
        .unwrap();
        let (tx, rx) = mpsc::channel();
        let dest = dir.path().join("o.png");
        e.request_export(
            &doc,
            None,
            dest.clone(),
            ExportFormat::Png,
            None,
            false,
            move |r| {
                tx.send(r).unwrap();
            },
        )
        .unwrap()
        .detach();
        let rep = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        assert_eq!(rep.path, dest);
        assert!(dest.exists());
        assert!(e.shutdown_blocking(Duration::from_secs(5)));
    }

    #[test]
    fn request_encode_returns_png_bytes_without_touching_disk() {
        let dir = tempfile::tempdir().unwrap();
        let e = Arc::new(engine());
        let base =
            Arc::new(DecodedImage::new(Size::new(8, 6), crate::PixelFormat::Rgb8, vec![9; 144]).unwrap());
        let mut doc = EditDoc::new(base);
        doc.set_crop(Some(crate::CropRect {
            x: 1,
            y: 1,
            w: 5,
            h: 4,
        }))
        .unwrap();
        let (tx, rx) = mpsc::channel();
        e.request_encode(&doc, ExportFormat::PngFast, None, move |r| {
            tx.send(r).unwrap();
        })
        .unwrap()
        .detach();
        let enc = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        assert_eq!(enc.size, Size::new(5, 4));
        assert_eq!(enc.format, ExportFormat::PngFast);
        let back = image::load_from_memory_with_format(&enc.bytes, image::ImageFormat::Png).unwrap();
        assert_eq!((back.width(), back.height()), (5, 4));
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            0,
            "no escribe nada"
        );

        // Soltar el Request cancela; el callback llega igualmente, una vez.
        let (tx, rx) = mpsc::channel();
        drop(e.request_encode(&doc, ExportFormat::Png, None, move |r| {
            tx.send(r.map(|_| ())).unwrap();
        }));
        let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(r, Ok(()) | Err(CoreError::Cancelled)), "{r:?}");
        assert!(e.shutdown_blocking(Duration::from_secs(5)));
    }
}
