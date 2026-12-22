//! Bomba de descompresión: memoria del proceso (T36).
//!
//! Binario de test propio (un solo test) para que el pico de RSS (`VmHWM`) no
//! se contamine con otros tests en paralelo. Solo Linux (`/proc/self/status`).
//!
//! Sin asignador contador (`unsafe_code = "forbid"`): medimos el pico de RSS y
//! declaramos reservas imposibles. Si el decodificador intentase reservar los
//! gigabytes que anuncia la cabecera, el proceso abortaría o el RSS se dispararía.
//! Presupuesto: < 32 MiB de crecimiento del pico y < 2 s en rechazarlas todas.

#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};

use imedit_core::{Config, CoreError, Engine, Size};

fn vm_hwm_kib() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    s.lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
        .expect("VmHWM en /proc/self/status")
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

fn png_bomb(w: u32, h: u32, color_type: u8) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    // zlib vacío válido (bloque stored de longitud 0) + adler32(∅) = 1.
    chunk(
        &mut out,
        b"IDAT",
        &[0x78, 0x01, 0x01, 0x00, 0x00, 0xFF, 0xFF, 0, 0, 0, 1],
    );
    chunk(&mut out, b"IEND", &[]);
    out
}

#[tokio::test]
async fn bomb_does_not_grow_rss() {
    let tmp = tempfile::tempdir().unwrap();
    let cases = [
        ("rgb_30k.png", png_bomb(30_000, 30_000, 2)), // 2,7 GB > 1 GiB
        ("rgba_max.png", png_bomb(0x7FFF_FFFF, 0x7FFF_FFFF, 6)), // máximo del PNG
        ("rgba_ancha.png", png_bomb(65_535, 2, 6)),   // en el límite de lado: cabe
        ("rgba_20k.png", png_bomb(20_000, 20_000, 6)), // 1,6 GB > 1 GiB
    ];
    let e = Engine::new(Config {
        workers: 1,
        ..Config::default()
    });
    // Calentar el motor (runtime, planificador) con un error barato.
    let _ = e.open(&tmp.path().join("nada.png"), None, |_| {}).await;
    let before = vm_hwm_kib();
    let t0 = Instant::now();
    for (name, bytes) in &cases {
        let p = tmp.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        for preview in [None, Some(Size::new(256, 256))] {
            let r = e.open(&p, preview, |_| {}).await;
            let err = r.as_ref().map(|_| ()).expect_err(name);
            // La ancha cabe en los límites y falla al leer unos datos que no existen.
            let want = if *name == "rgba_ancha.png" {
                matches!(err, CoreError::Decode { .. })
            } else {
                matches!(err, CoreError::TooLarge { .. })
            };
            assert!(want, "{name}: {err:?}");
        }
    }
    let grew = vm_hwm_kib().saturating_sub(before);
    eprintln!("pico de RSS: +{grew} KiB en {:?}", t0.elapsed());
    assert!(grew < 32 * 1024, "el pico de RSS creció {grew} KiB");
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "rechazar por cabecera es inmediato: {:?}",
        t0.elapsed()
    );
    assert_eq!(e.metrics().decode_budget_in_use, 0);
    assert!(e.shutdown(Duration::from_secs(5)).await);
}
