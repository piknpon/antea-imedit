//! `imedit bench`: medición de las rutas calientes sin abrir la GUI
//! (protocolo `Docs/base/antea-imedit---metricas.md`).
//!
//! Por archivo e iteración, con la caché vacía en cada apertura (se cierra la sesión):
//! * `info`: solo la cabecera (latencia de apertura).
//! * `full`: decodificación completa.
//! * `preview`: vista previa para una pantalla de 1920×1080 (sale de la completa).
//! * `export_png`, `export_png_fast`, `export_jpeg`, `export_webp`: componer (recorte + 3 anotaciones)
//!   y codificar en una carpeta temporal que se borra al terminar.
//!
//! Reporta mediana, p95, máximo y media por operación; RSS pico (`VmHWM`) y RSS
//! tras cerrar todo (retención), y las estadísticas del motor.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::{Args, ValueEnum};
use imedit_core::{
    Color, CoreError, CropRect, DrawCommand, EditDoc, Engine, ExportFormat, Format, MetricsSnapshot, PointF,
    RectF, Size, StrokeStyle,
};
use serde_json::json;

#[derive(Args, Debug)]
pub struct BenchArgs {
    /// Carpeta con imágenes, o una imagen.
    path: PathBuf,
    /// Operaciones a medir (separadas por comas).
    #[arg(long, value_enum, value_delimiter = ',', default_values_t = Op::ALL)]
    ops: Vec<Op>,
    /// Repeticiones por archivo.
    #[arg(long, default_value_t = 3)]
    iters: usize,
    /// Máximo de archivos a usar.
    #[arg(long, default_value_t = 50)]
    limit: usize,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Info,
    Full,
    Preview,
    Export,
}

impl Op {
    const ALL: [Op; 4] = [Op::Info, Op::Full, Op::Preview, Op::Export];
}

/// Latencias de una operación.
#[derive(Debug, Default)]
struct Series {
    name: &'static str,
    lat: Vec<Duration>,
    errors: usize,
}

impl Series {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }

    fn record(&mut self, started: Instant, ok: bool) {
        if ok {
            self.lat.push(started.elapsed());
        } else {
            self.errors += 1;
        }
    }

    fn pct(&self, p: f64) -> Duration {
        let mut v = self.lat.clone();
        v.sort_unstable();
        v.get(((v.len().max(1) - 1) as f64 * p).round() as usize)
            .copied()
            .unwrap_or_default()
    }

    fn mean(&self) -> Duration {
        let n = u32::try_from(self.lat.len()).unwrap_or(u32::MAX).max(1);
        self.lat.iter().sum::<Duration>() / n
    }

    fn json(&self) -> serde_json::Value {
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        json!({
            "op": self.name, "n": self.lat.len(), "errors": self.errors,
            "p50_ms": ms(self.pct(0.5)), "p95_ms": ms(self.pct(0.95)),
            "max_ms": ms(self.pct(1.0)), "mean_ms": ms(self.mean()),
        })
    }
}

/// (VmRSS, VmHWM) del proceso en KiB (Linux).
fn rss_kib() -> Option<(u64, u64)> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let field = |k: &str| {
        s.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
    };
    Some((field("VmRSS:")?, field("VmHWM:")?))
}

async fn list_images(path: &Path, limit: usize) -> Result<Vec<PathBuf>, CoreError> {
    let md = tokio::fs::metadata(path)
        .await
        .map_err(|e| CoreError::io(path, &e))?;
    if md.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut dir = tokio::fs::read_dir(path)
        .await
        .map_err(|e| CoreError::io(path, &e))?;
    let mut out = Vec::new();
    while let Some(entry) = dir.next_entry().await.map_err(|e| CoreError::io(path, &e))? {
        let p = entry.path();
        if Format::from_path(&p).is_some() {
            out.push(p);
        }
    }
    out.sort();
    out.truncate(limit);
    if out.is_empty() {
        return Err(CoreError::InvalidArgument(format!(
            "no hay imágenes en {}",
            path.display()
        )));
    }
    Ok(out)
}

/// Documento de prueba: recorte del 80 % central y tres anotaciones.
fn sample_doc(full: std::sync::Arc<imedit_core::DecodedImage>) -> Result<EditDoc, CoreError> {
    let s = full.size();
    let mut doc = EditDoc::new(full);
    let (w, h) = (s.width as f32, s.height as f32);
    doc.set_crop(Some(CropRect {
        x: s.width / 10,
        y: s.height / 10,
        w: (s.width * 8 / 10).max(1),
        h: (s.height * 8 / 10).max(1),
    }))?;
    doc.add_command(DrawCommand::Stroke {
        points: (0..64)
            .map(|i| {
                PointF::new(
                    w * (0.15 + 0.7 * i as f32 / 63.0),
                    h * (0.5 + 0.2 * (i as f32 / 5.0).sin()),
                )
            })
            .collect(),
        width: (w / 200.0).max(2.0),
        color: Color::rgba(255, 40, 80, 220),
    })?;
    doc.add_command(DrawCommand::Rect {
        rect: RectF::new(w * 0.2, h * 0.2, w * 0.3, h * 0.2),
        stroke: Some(StrokeStyle {
            width: (w / 300.0).max(2.0),
            color: Color::WHITE,
        }),
        fill: Some(Color::rgba(0, 0, 0, 96)),
    })?;
    doc.add_command(DrawCommand::Ellipse {
        rect: RectF::new(w * 0.55, h * 0.3, w * 0.2, h * 0.3),
        stroke: Some(StrokeStyle {
            width: (w / 300.0).max(2.0),
            color: Color::rgb(40, 200, 255),
        }),
        fill: None,
    })?;
    Ok(doc)
}

pub async fn run(engine: &Engine, args: BenchArgs, json: bool) -> Result<ExitCode, CoreError> {
    let files = list_images(&args.path, args.limit.max(1)).await?;
    let has = |op| args.ops.contains(&op);
    let tmp = std::env::temp_dir().join(format!("imedit-bench-{}", std::process::id()));
    if has(Op::Export) {
        tokio::fs::create_dir_all(&tmp)
            .await
            .map_err(|e| CoreError::io(&tmp, &e))?;
    }
    let mut info = Series::new("info");
    let mut full = Series::new("full");
    let mut preview = Series::new("preview");
    let mut exports = [
        (Series::new("export_png"), ExportFormat::Png),
        (Series::new("export_png_fast"), ExportFormat::PngFast),
        (Series::new("export_jpeg"), ExportFormat::Jpeg { quality: 90 }),
        (Series::new("export_webp"), ExportFormat::WebpLossless),
    ];
    let screen = Size::new(1920, 1080);
    let started = Instant::now();

    for _ in 0..args.iters.max(1) {
        for path in &files {
            if has(Op::Info) {
                let t = Instant::now();
                info.record(t, engine.info(path).await.is_ok());
            }
            if has(Op::Preview) {
                let t = Instant::now();
                let mut at = None;
                let r = engine
                    .open(path, Some(screen), |stage| {
                        if matches!(stage, imedit_core::OpenStage::Preview(_)) {
                            at = Some(t.elapsed());
                        }
                    })
                    .await;
                match (r, at) {
                    (Ok((session, _)), Some(d)) => {
                        preview.lat.push(d);
                        engine.close(session);
                    }
                    _ => preview.errors += 1,
                }
            }
            if !(has(Op::Full) || has(Op::Export)) {
                continue;
            }
            let t = Instant::now();
            let opened = engine.open(path, None, |_| {}).await;
            full.record(t, opened.is_ok());
            let Ok((session, img)) = opened else { continue };
            if has(Op::Export) {
                let doc = sample_doc(img)?;
                for (series, fmt) in &mut exports {
                    let dest = tmp.join(format!("bench.{}", fmt.extension()));
                    let t = Instant::now();
                    let r = engine
                        .export(&doc, Some(&session), &dest, *fmt, None, false)
                        .await;
                    series.record(t, r.is_ok());
                }
            } else {
                drop(img);
            }
            engine.close(session);
        }
    }
    let wall = started.elapsed();
    if has(Op::Export) {
        let _ = tokio::fs::remove_dir_all(&tmp).await;
    }

    let mut series: Vec<&Series> = Vec::new();
    for (op, s) in [(Op::Info, &info), (Op::Preview, &preview), (Op::Full, &full)] {
        if has(op) || (op == Op::Full && has(Op::Export)) {
            series.push(s);
        }
    }
    if has(Op::Export) {
        series.extend(exports.iter().map(|(s, _)| s));
    }
    let rss = rss_kib();
    let m = engine.metrics();
    if json {
        print_json(&files, args.iters, wall, &series, rss, &m);
    } else {
        print_table(&files, args.iters, wall, &series, rss, &m);
    }
    let failed = series.iter().any(|s| s.errors > 0);
    Ok(if failed {
        ExitCode::from(4)
    } else {
        ExitCode::SUCCESS
    })
}

fn print_json(
    files: &[PathBuf],
    iters: usize,
    wall: Duration,
    series: &[&Series],
    rss: Option<(u64, u64)>,
    m: &MetricsSnapshot,
) {
    println!(
        "{}",
        json!({
            "files": files.len(), "iters": iters, "workers": m.sched.workers,
            "wall_s": wall.as_secs_f64(),
            "ops": series.iter().map(|s| s.json()).collect::<Vec<_>>(),
            "rss_after_close_kib": rss.map(|r| r.0), "peak_rss_kib": rss.map(|r| r.1),
            "sched": { "executed": m.sched.executed, "skipped": m.sched.skipped },
            "pool": { "hits": m.pool.hits, "misses": m.pool.misses,
                      "retained_bytes": m.pool.retained_bytes, "discarded": m.pool.discarded },
            "cache": { "entries": m.cache.entries, "bytes": m.cache.bytes, "evictions": m.cache.evictions },
        })
    );
}

fn print_table(
    files: &[PathBuf],
    iters: usize,
    wall: Duration,
    series: &[&Series],
    rss: Option<(u64, u64)>,
    m: &MetricsSnapshot,
) {
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    println!(
        "{} archivos × {iters} iteraciones, {} hilos, {:.2} s",
        files.len(),
        m.sched.workers,
        wall.as_secs_f64()
    );
    println!(
        "{:<12} {:>6} {:>10} {:>10} {:>10} {:>10} {:>7}",
        "operación", "n", "p50 ms", "p95 ms", "máx ms", "media ms", "errores"
    );
    for s in series {
        println!(
            "{:<12} {:>6} {:>10.2} {:>10.2} {:>10.2} {:>10.2} {:>7}",
            s.name,
            s.lat.len(),
            ms(s.pct(0.5)),
            ms(s.pct(0.95)),
            ms(s.pct(1.0)),
            ms(s.mean()),
            s.errors
        );
    }
    if let Some((now, peak)) = rss {
        println!(
            "RSS pico {} · tras cerrar {}",
            super::out::bytes(peak * 1024),
            super::out::bytes(now * 1024)
        );
    }
    println!(
        "pool: {} aciertos / {} fallos, retiene {} · caché: {} entradas, {}",
        m.pool.hits,
        m.pool.misses,
        super::out::bytes(m.pool.retained_bytes as u64),
        m.cache.entries,
        super::out::bytes(m.cache.bytes as u64)
    );
}
