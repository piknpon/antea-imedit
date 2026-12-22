//! `imedit`: CLI de antea-imedit.
//!
//! Adaptador **delgado**: lee argumentos, llama a `imedit-core` (los mismos casos
//! de uso que la UI) e imprime. Ninguna lógica de recorte, dibujo, decodificación
//! ni codificación vive aquí.
//!
//! Códigos de salida: 0 bien · 1 interno · 2 uso/argumentos · 3 E/S ·
//! 4 contenido (no se puede decodificar, formato no soportado, demasiado grande) ·
//! 5 el motor no se cerró a tiempo.

mod bench;
mod draw_json;
mod out;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use imedit_core::codec::DEFAULT_JPEG_QUALITY;
use imedit_core::{Config, CoreError, CropRect, DrawCommand, EditDoc, Engine, ExportFormat, Format, Size};

#[derive(Parser, Debug)]
#[command(
    name = "imedit",
    version,
    about = "antea-imedit — editor de imágenes ligero (CLI)"
)]
struct Cli {
    #[command(flatten)]
    global: Global,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Debug)]
struct Global {
    /// Hilos de trabajo (por defecto: núcleos - 1, máx. 8).
    #[arg(long, global = true, value_name = "N")]
    workers: Option<usize>,
    /// Salida JSON (una línea por resultado).
    #[arg(long, global = true)]
    json: bool,
    /// Fuente TTF/OTF para las anotaciones de texto.
    #[arg(long, global = true, value_name = "TTF")]
    font: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Formato y dimensiones (solo la cabecera, sin decodificar).
    Info {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Recorta, anota, redimensiona y exporta una imagen.
    Edit(EditArgs),
    /// Mide apertura, decodificación, vista previa y exportación (sin GUI).
    Bench(bench::BenchArgs),
    /// Formatos de lectura y escritura.
    Formats,
}

#[derive(Args, Debug)]
struct EditArgs {
    input: PathBuf,
    /// Archivo de salida; el formato sale de la extensión (.png, .jpg, .webp).
    #[arg(short, long, value_name = "SALIDA")]
    output: PathBuf,
    /// Recorte en píxeles de la imagen: x,y,ancho,alto.
    #[arg(long, value_name = "X,Y,W,H", value_parser = parse_crop)]
    crop: Option<CropRect>,
    /// Tamaño final exacto (tras el recorte).
    #[arg(long, value_name = "WxH", value_parser = parse_size, conflicts_with = "fit")]
    resize: Option<Size>,
    /// Reducir para caber en esta caja conservando la proporción (nunca amplía).
    #[arg(long, value_name = "WxH", value_parser = parse_size)]
    fit: Option<Size>,
    /// Anotaciones en JSON (ver `Docs/cli`).
    #[arg(long, value_name = "JSON")]
    draw: Option<PathBuf>,
    /// Calidad JPEG (1-100).
    #[arg(long, value_name = "Q", value_parser = clap::value_parser!(u8).range(1..=100))]
    quality: Option<u8>,
    /// Permite que la salida sea el propio archivo de entrada.
    #[arg(long)]
    overwrite: bool,
}

fn parse_crop(s: &str) -> Result<CropRect, String> {
    let v: Vec<u32> = s
        .split(',')
        .map(|p| p.trim().parse::<u32>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("«{s}»: se esperan cuatro enteros x,y,ancho,alto"))?;
    match v[..] {
        [x, y, w, h] if w > 0 && h > 0 => Ok(CropRect { x, y, w, h }),
        [_, _, _, _] => Err("el recorte no puede tener 0 de ancho o alto".into()),
        _ => Err(format!("«{s}»: se esperan cuatro enteros x,y,ancho,alto")),
    }
}

fn parse_size(s: &str) -> Result<Size, String> {
    let (w, h) = s
        .split_once(['x', 'X', '×'])
        .ok_or_else(|| format!("«{s}»: se espera ANCHOxALTO"))?;
    match (w.trim().parse::<u32>(), h.trim().parse::<u32>()) {
        (Ok(w), Ok(h)) if w > 0 && h > 0 => Ok(Size::new(w, h)),
        _ => Err(format!("«{s}»: se espera ANCHOxALTO con enteros positivos")),
    }
}

fn exit_code(e: &CoreError) -> ExitCode {
    ExitCode::from(match e {
        CoreError::InvalidArgument(_) | CoreError::InvalidCrop(_) => 2,
        CoreError::NotFound(_) | CoreError::NotAFile(_) | CoreError::Io { .. } => 3,
        CoreError::Unsupported(_) | CoreError::Decode { .. } | CoreError::TooLarge { .. } => 4,
        CoreError::Encode(_) | CoreError::Internal(_) | CoreError::Cancelled | CoreError::ShutDown => 1,
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Un solo hilo para el reactor: el trabajo pesado va al pool del core.
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("error: no se pudo crear el runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    let code = rt.block_on(run(cli));
    rt.shutdown_timeout(Duration::from_millis(100));
    code
}

async fn run(cli: Cli) -> ExitCode {
    let json = cli.global.json;
    let has_font = cli.global.font.is_some();
    let mut config = Config {
        font_path: cli.global.font.clone(),
        ..Config::default()
    };
    if let Some(w) = cli.global.workers {
        config.workers = w.max(1);
    }
    let engine = Engine::new(config);
    let result = dispatch(&engine, cli.cmd, json, has_font).await;
    let clean = engine.shutdown(Duration::from_secs(10)).await;
    match result {
        Ok(code) if clean => code,
        Ok(_) => {
            eprintln!("aviso: algunos trabajos no terminaron a tiempo");
            ExitCode::from(5)
        }
        Err(e) => {
            out::error(&e, json);
            exit_code(&e)
        }
    }
}

async fn dispatch(engine: &Engine, cmd: Cmd, json: bool, has_font: bool) -> Result<ExitCode, CoreError> {
    match cmd {
        Cmd::Info { files } => {
            let mut first_error = None;
            for f in files {
                match engine.info(&f).await {
                    Ok((info, _)) => out::info(&f, &info, json),
                    Err(e) => {
                        out::item_error(&f, &e, json);
                        first_error.get_or_insert(exit_code(&e));
                    }
                }
            }
            Ok(first_error.unwrap_or(ExitCode::SUCCESS))
        }
        Cmd::Edit(args) => edit(engine, args, json, has_font).await,
        Cmd::Bench(args) => bench::run(engine, args, json).await,
        Cmd::Formats => {
            out::formats(Format::supported(), json);
            Ok(ExitCode::SUCCESS)
        }
    }
}

async fn edit(engine: &Engine, args: EditArgs, json: bool, has_font: bool) -> Result<ExitCode, CoreError> {
    // Validar lo barato antes de decodificar nada.
    let format = match args.quality {
        Some(q) => match ExportFormat::from_path(&args.output, q)? {
            f @ ExportFormat::Jpeg { .. } => f,
            _ => {
                return Err(CoreError::InvalidArgument(
                    "--quality solo se aplica a la salida JPEG".into(),
                ));
            }
        },
        None => ExportFormat::from_path(&args.output, DEFAULT_JPEG_QUALITY)?,
    };
    let commands = match &args.draw {
        Some(p) => draw_json::parse(&read_text(p).await?)?,
        None => Vec::new(),
    };
    if !has_font && commands.iter().any(|c| matches!(c, DrawCommand::Text { .. })) {
        return Err(CoreError::InvalidArgument(
            "--draw tiene textos: indica la fuente con --font ruta.ttf".into(),
        ));
    }

    let (session, full) = engine.open(&args.input, None, |_| {}).await?;
    let mut doc = EditDoc::new(full);
    if let Some(c) = args.crop {
        doc.set_crop(Some(c))?;
    }
    for cmd in commands {
        doc.add_command(cmd)?;
    }
    let region = doc.crop().map_or(doc.base_size(), |c| c.size());
    let resize = args.resize.or_else(|| args.fit.map(|b| region.fit_within(b)));
    let report = engine
        .export(&doc, Some(&session), &args.output, format, resize, args.overwrite)
        .await?;
    out::exported(&report, json);
    drop(doc);
    engine.close(session);
    Ok(ExitCode::SUCCESS)
}

async fn read_text(path: &Path) -> Result<String, CoreError> {
    tokio::fs::read_to_string(path)
        .await
        .map_err(|e| CoreError::io(path, &e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_and_size_parsers() {
        assert_eq!(
            parse_crop("1, 2,30,40").unwrap(),
            CropRect {
                x: 1,
                y: 2,
                w: 30,
                h: 40
            }
        );
        assert!(parse_crop("1,2,3").is_err());
        assert!(parse_crop("1,2,0,4").is_err());
        assert!(parse_crop("-1,2,3,4").is_err());
        assert_eq!(parse_size("800x600").unwrap(), Size::new(800, 600));
        assert_eq!(parse_size("800×600").unwrap(), Size::new(800, 600));
        assert!(parse_size("800").is_err());
        assert!(parse_size("0x5").is_err());
    }
}
