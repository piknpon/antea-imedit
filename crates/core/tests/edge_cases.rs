//! Casos límite del motor (T36): entradas hostiles, documentos extremos y
//! abrir/cancelar en bucle.
//!
//! Todo ocurre en directorios temporales (`tempfile`); nunca se toca `$HOME`.
//! La bomba de descompresión con medida de RSS vive en `tests/bomb_rss.rs`
//! (binario propio, para que el pico no se mezcle con estos tests).

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use image::{Rgb, RgbImage};
use imedit_core::{
    Color, Config, CoreError, CropRect, DrawCommand, EditDoc, Engine, ExportFormat, OpenEvent, PointF, RectF,
    Size, StrokeStyle,
};

// ------------------------------------------------------------------ utilidades

fn engine() -> Engine {
    Engine::new(Config {
        workers: 2,
        ..Config::default()
    })
}

fn write_png(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let img = RgbImage::from_fn(w, h, |x, y| Rgb([x as u8, y as u8, (x ^ y) as u8]));
    let p = dir.join(name);
    img.save_with_format(&p, image::ImageFormat::Png).unwrap();
    p
}

fn write_bytes(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// PNG con una cabecera de `w`×`h` y unos datos vacíos (CRC correctos).
fn png_header_only(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(
        &mut out,
        b"IDAT",
        &[0x78, 0x01, 0x01, 0x00, 0x00, 0xFF, 0xFF, 0, 0, 0, 1],
    );
    chunk(&mut out, b"IEND", &[]);
    out
}

async fn open_err(e: &Engine, p: &Path) -> CoreError {
    match e.open(p, Some(Size::new(64, 64)), |_| {}).await {
        Ok((s, _)) => panic!("{} debía fallar y abrió {:?}", p.display(), s.info),
        Err(err) => err,
    }
}

fn stroke(points: &[(f32, f32)], width: f32) -> DrawCommand {
    DrawCommand::Stroke {
        points: points.iter().map(|&(x, y)| PointF::new(x, y)).collect(),
        width,
        color: Color::rgb(255, 0, 0),
    }
}

// ------------------------------------------------------------ archivos hostiles

#[tokio::test]
async fn hostile_files_fail_without_panicking() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let e = engine();

    let mut truncated = std::fs::read(write_png(dir, "ok.png", 64, 48)).unwrap();
    truncated.truncate(truncated.len() / 2);
    let cases = [
        ("vacio.png", Vec::new()),
        ("truncado.png", truncated),
        ("texto.png", b"esto no es una imagen".to_vec()),
        ("cero.png", png_header_only(0, 0)),
        ("ancho-cero.png", png_header_only(0, 10)),
        ("solo-cabecera.png", png_header_only(16, 16)),
        ("firma.png", b"\x89PNG\r\n\x1a\n".to_vec()),
    ];
    for (name, bytes) in &cases {
        let err = open_err(&e, &write_bytes(dir, name, bytes)).await;
        assert!(err.is_content_error(), "{name}: {err:?}");
    }

    // Ni existe ni es un archivo.
    assert!(matches!(
        open_err(&e, &dir.join("no-esta.png")).await,
        CoreError::NotFound(_)
    ));
    let sub = dir.join("carpeta.png");
    std::fs::create_dir(&sub).unwrap();
    assert!(!matches!(open_err(&e, &sub).await, CoreError::Internal(_)));

    // Tras los errores, el presupuesto de decodificación queda libre.
    assert_eq!(e.metrics().decode_budget_in_use, 0);
    assert!(e.shutdown(Duration::from_secs(5)).await);
}

#[tokio::test]
async fn misleading_extension_is_detected_by_content() {
    let tmp = tempfile::tempdir().unwrap();
    let png = std::fs::read(write_png(tmp.path(), "a.png", 30, 20)).unwrap();
    let p = write_bytes(tmp.path(), "en-realidad-png.jpg", &png);
    let e = engine();
    let (session, full) = e.open(&p, None, |_| {}).await.unwrap();
    assert_eq!(full.size(), Size::new(30, 20));
    assert_eq!(session.info.size, Size::new(30, 20));
    e.close(session);
}

#[tokio::test]
async fn one_pixel_image_round_trips() {
    let tmp = tempfile::tempdir().unwrap();
    let p = write_png(tmp.path(), "uno.png", 1, 1);
    let e = engine();
    let (session, full) = e.open(&p, Some(Size::new(256, 256)), |_| {}).await.unwrap();
    assert_eq!(full.size(), Size::new(1, 1));
    let mut doc = EditDoc::new(full);
    // Un recorte que cubre la imagen entera equivale a no recortar.
    assert_eq!(doc.set_crop(Some(CropRect::full(Size::new(1, 1)))).unwrap(), None);
    doc.add_command(stroke(&[(0.5, 0.5)], 4.0)).unwrap();
    for (name, fmt) in [
        ("o.png", ExportFormat::Png),
        ("o.jpg", ExportFormat::Jpeg { quality: 90 }),
        ("o.webp", ExportFormat::WebpLossless),
    ] {
        let dest = tmp.path().join(name);
        let r = e
            .export(&doc, Some(&session), &dest, fmt, None, false)
            .await
            .unwrap();
        assert_eq!(r.size, Size::new(1, 1), "{name}");
        assert_eq!(image::open(&dest).unwrap().width(), 1, "{name}");
    }
    // Redimensionar a 0 no tiene sentido: error, no pánico.
    let r = e
        .export(
            &doc,
            None,
            &tmp.path().join("cero.png"),
            ExportFormat::Png,
            Some(Size::new(0, 0)),
            false,
        )
        .await;
    assert!(r.is_err(), "{r:?}");
    e.close(session);
}

// ------------------------------------------------------------ documento extremo

#[tokio::test]
async fn crop_outside_the_image_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let e = engine();
    let (session, full) = e
        .open(&write_png(tmp.path(), "a.png", 40, 30), None, |_| {})
        .await
        .unwrap();
    let size = full.size();
    let mut doc = EditDoc::new(full);
    for c in [
        CropRect {
            x: 100,
            y: 0,
            w: 10,
            h: 10,
        },
        CropRect {
            x: 35,
            y: 0,
            w: 10,
            h: 10,
        },
        CropRect {
            x: 0,
            y: 0,
            w: 0,
            h: 10,
        },
        CropRect {
            x: u32::MAX,
            y: u32::MAX,
            w: u32::MAX,
            h: 1,
        },
    ] {
        assert!(
            matches!(doc.set_crop(Some(c)), Err(CoreError::InvalidCrop(_))),
            "{c:?}"
        );
    }
    // Un arrastre que empieza y acaba fuera queda vacío al acotarlo.
    assert!(CropRect::from_corners((-50, -50), (-10, -10), size).is_err());
    assert!(CropRect::from_corners((500, 0), (900, 30), size).is_err());
    // Uno que cruza la imagen se acota a ella.
    let c = CropRect::from_corners((-10, -10), (20, 1000), size).unwrap();
    assert_eq!(
        c,
        CropRect {
            x: 0,
            y: 0,
            w: 20,
            h: 30
        }
    );
    assert!(!doc.is_dirty(), "los recortes rechazados no tocan el documento");
    e.close(session);
}

#[test]
fn degenerate_commands_are_validated() {
    let base = imedit_core::DecodedImage::new(Size::new(4, 4), imedit_core::PixelFormat::Rgb8, vec![0; 48]);
    let mut doc = EditDoc::new(Arc::new(base.unwrap()));
    let text = |t: &str, size_px: f32| DrawCommand::Text {
        origin: PointF::new(0.0, 0.0),
        size_px,
        color: Color::BLACK,
        text: t.to_owned(),
    };
    let rect = |w: f32, stroke: Option<StrokeStyle>, fill: Option<Color>| DrawCommand::Rect {
        rect: RectF {
            x: 0.0,
            y: 0.0,
            w,
            h: 2.0,
        },
        stroke,
        fill,
    };
    let red = StrokeStyle {
        width: 1.0,
        color: Color::rgb(255, 0, 0),
    };
    for bad in [
        text("", 12.0),
        text("hola", 0.0),
        text("hola", f32::NAN),
        stroke(&[], 2.0),
        stroke(&[(0.0, 0.0)], 0.0),
        stroke(&[(f32::INFINITY, 0.0)], 2.0),
        rect(0.0, Some(red), None),
        rect(2.0, None, None),
        rect(2.0, Some(StrokeStyle { width: -1.0, ..red }), None),
    ] {
        assert!(
            matches!(doc.add_command(bad.clone()), Err(CoreError::InvalidArgument(_))),
            "{bad:?}"
        );
    }
    assert!(doc.commands().is_empty());
    // Un trazo de un solo punto es un toque válido.
    doc.add_command(stroke(&[(1.0, 1.0)], 2.0)).unwrap();
    assert_eq!(doc.commands().len(), 1);
}

#[tokio::test]
async fn ten_thousand_commands_export_and_bounded_history() {
    let tmp = tempfile::tempdir().unwrap();
    let e = engine();
    let (session, full) = e
        .open(&write_png(tmp.path(), "a.png", 800, 600), None, |_| {})
        .await
        .unwrap();
    let mut doc = EditDoc::new(full);
    for i in 0..10_000u32 {
        let (x, y) = ((i % 100) as f32 * 8.0, (i / 100) as f32 * 6.0);
        let cmd = match i % 3 {
            0 => stroke(&[(x, y), (x + 5.0, y + 3.0), (x + 7.0, y)], 2.0),
            1 => DrawCommand::Rect {
                rect: RectF { x, y, w: 6.0, h: 4.0 },
                stroke: Some(StrokeStyle {
                    width: 1.0,
                    color: Color::rgb(0, 0, 255),
                }),
                fill: None,
            },
            _ => DrawCommand::Ellipse {
                rect: RectF { x, y, w: 6.0, h: 4.0 },
                stroke: None,
                fill: Some(Color::rgba(0, 255, 0, 128)),
            },
        };
        doc.add_command(cmd).unwrap();
    }
    doc.set_crop(Some(CropRect {
        x: 100,
        y: 50,
        w: 500,
        h: 400,
    }))
    .unwrap();
    assert_eq!(doc.commands().len(), 10_000);

    let t0 = Instant::now();
    let dest = tmp.path().join("muchos.png");
    let r = e
        .export(&doc, Some(&session), &dest, ExportFormat::Png, None, false)
        .await
        .unwrap();
    assert_eq!(r.size, Size::new(500, 400));
    assert!(
        t0.elapsed() < Duration::from_secs(20),
        "exportar 10 000 comandos: {:?}",
        t0.elapsed()
    );

    // El historial guarda operaciones con tope (5 000 por defecto), no bitmaps.
    let mut undone = 0;
    while doc.undo().is_some() {
        undone += 1;
    }
    assert_eq!(undone, 5_000);
    assert_eq!(doc.commands().len(), 5_001, "el recorte y 4 999 trazos deshechos");
    assert!(doc.history_bytes() < 64 << 20);
    e.close(session);
}

// ------------------------------------------------------------ abrir y cancelar

#[test]
fn open_and_cancel_a_hundred_times_leaks_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = (0..4)
        .map(|i| write_png(tmp.path(), &format!("{i}.png"), 600, 400))
        .collect();
    let e = Arc::new(engine());

    // Soltar el Request en cuanto se pide: siempre llega un final, nunca una sesión a medias.
    let finals = Arc::new(Mutex::new(Vec::new()));
    for i in 0..100 {
        let f = Arc::clone(&finals);
        let req = e
            .request_open(
                paths[i % paths.len()].clone(),
                Some(Size::new(128, 128)),
                move |ev| {
                    if !matches!(ev, Ok(OpenEvent::Stage(_))) {
                        f.lock().unwrap().push(ev.is_ok());
                    }
                },
            )
            .unwrap();
        drop(req);
    }
    // Una última apertura completa, para esperar a que el runtime vacíe la cola.
    let (tx, rx) = mpsc::channel();
    let last = e
        .request_open(paths[0].clone(), None, move |ev| {
            if let Ok(OpenEvent::Done(s)) = ev {
                let _ = tx.send(s);
            }
        })
        .unwrap();
    let session = rx
        .recv_timeout(Duration::from_secs(20))
        .expect("la última apertura termina");
    drop(last);

    let deadline = Instant::now() + Duration::from_secs(10);
    while finals.lock().unwrap().len() < 100 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        finals.lock().unwrap().len(),
        100,
        "cada petición recibe exactamente un final"
    );

    e.close(session);
    let m = e.metrics();
    assert_eq!(m.decode_budget_in_use, 0, "{m:?}");
    assert_eq!(m.sched.in_flight, 0, "{m:?}");
    assert!(m.cache.bytes <= m.cache.capacity, "{m:?}");
    assert!(
        m.pool.retained_bytes <= imedit_core::PoolLimits::default().max_total_bytes,
        "{m:?}"
    );
    assert!(e.shutdown_blocking(Duration::from_secs(5)));
}

#[tokio::test]
async fn closing_releases_the_only_other_reference() {
    let tmp = tempfile::tempdir().unwrap();
    let p = write_png(tmp.path(), "a.png", 300, 200);
    let e = engine();
    for _ in 0..20 {
        let (session, full) = e.open(&p, Some(Size::new(64, 64)), |_| {}).await.unwrap();
        // La imagen vive en la caché y en nuestra mano: nada más la retiene.
        assert_eq!(Arc::strong_count(&full), 2);
        e.close(session);
        assert_eq!(Arc::strong_count(&full), 1, "cerrar la saca de la caché");
    }
    assert_eq!(e.metrics().cache.entries, 0);
}

#[tokio::test]
async fn concurrent_opens_only_the_last_survives() {
    let tmp = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = (0..8)
        .map(|i| write_png(tmp.path(), &format!("{i}.png"), 400, 300))
        .collect();
    let e = Arc::new(engine());
    let mut tasks = Vec::new();
    for p in &paths {
        let (e, p) = (Arc::clone(&e), p.clone());
        tasks.push(tokio::spawn(async move {
            e.open(&p, None, |_| {}).await.map(|(s, _)| s)
        }));
        tokio::task::yield_now().await;
    }
    let mut ok = Vec::new();
    for t in tasks {
        match t.await.unwrap() {
            Ok(s) => ok.push(s),
            Err(err) => assert_eq!(err, CoreError::Cancelled),
        }
    }
    assert!(!ok.is_empty(), "al menos la última apertura termina");
    assert_eq!(ok.last().map(|s| s.path.file_name()), Some(paths[7].file_name()));
    for s in ok {
        e.close(s);
    }
    assert_eq!(e.metrics().decode_budget_in_use, 0);
}
