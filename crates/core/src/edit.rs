//! Documento editable no destructivo e historial undo/redo.
//!
//! `EditDoc = Arc<imagen base inmutable> + Option<CropRect> + Vec<DrawCommand>`.
//! El historial guarda **operaciones inversas** y mueve los datos vectoriales
//! entre el documento y las pilas (sin copiarlos): deshacer un trazo cuesta
//! unos bytes, nunca una copia del bitmap.

use std::collections::VecDeque;
use std::mem;
use std::sync::Arc;

use crate::compose::RenderInput;
use crate::domain::{CropRect, DecodedImage, Size};
use crate::draw::DrawCommand;
use crate::error::{CoreError, Result};

/// Qué cambió en el documento tras una operación (para que la UI emita el
/// cambio mínimo: una fila insertada o quitada, un reinicio o el recorte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    CommandInserted(usize),
    CommandRemoved(usize),
    CommandsReset,
    CropChanged,
}

/// Topes del historial. Al pasarse, se descartan las operaciones más antiguas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryLimits {
    pub max_ops: usize,
    pub max_bytes: usize,
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self {
            max_ops: 5_000,
            max_bytes: 64 << 20,
        }
    }
}

/// Operación aplicable al documento. Al aplicarse devuelve su inversa,
/// llevándose (por movimiento) los datos que saca del documento.
#[derive(Debug)]
enum Op {
    Insert {
        index: usize,
        cmd: DrawCommand,
    },
    Remove {
        index: usize,
    },
    SetCrop(Option<CropRect>),
    /// Sustituye la lista entera de comandos (borrar todo y su inversa).
    Replace(Vec<DrawCommand>),
}

impl Op {
    /// Bytes estimados que retiene la operación en el historial.
    fn byte_cost(&self) -> usize {
        mem::size_of::<Self>()
            + match self {
                Op::Insert { cmd, .. } => heap_bytes(cmd),
                Op::Replace(cmds) => cmds.iter().map(|c| mem::size_of_val(c) + heap_bytes(c)).sum(),
                Op::Remove { .. } | Op::SetCrop(_) => 0,
            }
    }
}

fn heap_bytes(cmd: &DrawCommand) -> usize {
    match cmd {
        DrawCommand::Stroke { points, .. } => mem::size_of_val(points.as_slice()),
        DrawCommand::Text { text, .. } => text.len(),
        DrawCommand::Rect { .. } | DrawCommand::Ellipse { .. } => 0,
    }
}

/// Pilas de undo/redo. Cada entrada lleva el identificador del estado al que
/// se llega al aplicarla, para saber si el documento coincide con lo guardado.
#[derive(Debug)]
struct History {
    undo: VecDeque<(u64, Op)>,
    redo: Vec<(u64, Op)>,
    undo_bytes: usize,
    limits: HistoryLimits,
    /// Estado actual del documento.
    state: u64,
    next_state: u64,
}

impl History {
    fn new(limits: HistoryLimits) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            undo_bytes: 0,
            limits,
            state: 0,
            next_state: 1,
        }
    }

    /// Registra la inversa de una operación nueva: vacía el redo y aplica los topes.
    fn record(&mut self, inverse: Op) {
        self.redo.clear();
        let previous = self.state;
        self.state = self.next_state;
        self.next_state += 1;
        self.push_undo(previous, inverse);
    }

    fn push_undo(&mut self, target_state: u64, op: Op) {
        self.undo_bytes += op.byte_cost();
        self.undo.push_back((target_state, op));
        // La operación más reciente se conserva siempre (deshacer lo último debe
        // ser posible), aunque por sí sola supere `max_bytes`.
        while self.undo.len() > 1
            && (self.undo.len() > self.limits.max_ops || self.undo_bytes > self.limits.max_bytes)
        {
            let Some((_, old)) = self.undo.pop_front() else {
                break;
            };
            self.undo_bytes -= old.byte_cost();
        }
    }

    fn pop_undo(&mut self) -> Option<(u64, Op)> {
        let entry = self.undo.pop_back()?;
        self.undo_bytes -= entry.1.byte_cost();
        Some(entry)
    }
}

/// Documento editable.
#[derive(Debug)]
pub struct EditDoc {
    base: Arc<DecodedImage>,
    crop: Option<CropRect>,
    commands: Vec<DrawCommand>,
    history: History,
    revision: u64,
    saved_state: u64,
}

impl EditDoc {
    pub fn new(base: Arc<DecodedImage>) -> Self {
        Self::with_limits(base, HistoryLimits::default())
    }

    pub fn with_limits(base: Arc<DecodedImage>, limits: HistoryLimits) -> Self {
        Self {
            base,
            crop: None,
            commands: Vec::new(),
            history: History::new(limits),
            revision: 0,
            saved_state: 0,
        }
    }

    pub fn base(&self) -> &Arc<DecodedImage> {
        &self.base
    }

    pub fn base_size(&self) -> Size {
        self.base.size()
    }

    /// Recorte activo (`None` = imagen completa).
    pub fn crop(&self) -> Option<CropRect> {
        self.crop
    }

    pub fn commands(&self) -> &[DrawCommand] {
        &self.commands
    }

    /// Lo necesario para componer el resultado en otro hilo: el `Arc` de la base
    /// (sin copiar píxeles), el recorte y una copia de los comandos (datos vectoriales).
    pub fn snapshot(&self) -> RenderInput {
        RenderInput {
            base: Arc::clone(&self.base),
            crop: self.crop,
            commands: self.commands.clone(),
        }
    }

    /// Aumenta con cada cambio (también al deshacer o rehacer): la UI relee al verla cambiar.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// `true` si el contenido difiere del último [`EditDoc::mark_saved`] (o del original).
    pub fn is_dirty(&self) -> bool {
        self.history.state != self.saved_state
    }

    /// Marca el estado actual como guardado (tras exportar).
    pub fn mark_saved(&mut self) {
        self.saved_state = self.history.state;
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// Bytes estimados que retiene la pila de deshacer.
    pub fn history_bytes(&self) -> usize {
        self.history.undo_bytes
    }

    /// Añade una anotación al final (validada con [`DrawCommand::validate`]).
    pub fn add_command(&mut self, cmd: DrawCommand) -> Result<Change> {
        cmd.validate()?;
        let index = self.commands.len();
        Ok(self.perform(Op::Insert { index, cmd }))
    }

    pub fn remove_command(&mut self, index: usize) -> Result<Change> {
        if index >= self.commands.len() {
            return Err(CoreError::InvalidArgument(format!(
                "no hay anotación {index} (hay {})",
                self.commands.len()
            )));
        }
        Ok(self.perform(Op::Remove { index }))
    }

    /// Fija el recorte. Uno que cubre toda la imagen equivale a `None`.
    /// Devuelve `Ok(None)` si no cambia nada (no se registra en el historial).
    pub fn set_crop(&mut self, crop: Option<CropRect>) -> Result<Option<Change>> {
        let size = self.base.size();
        let crop = match crop {
            Some(c) if c.w == 0 || c.h == 0 || !c.fits_in(size) => {
                return Err(CoreError::InvalidCrop(format!(
                    "{}×{} en ({}, {}) no cabe en {}×{}",
                    c.w, c.h, c.x, c.y, size.width, size.height
                )));
            }
            Some(c) if c.is_full(size) => None,
            other => other,
        };
        if crop == self.crop {
            return Ok(None);
        }
        Ok(Some(self.perform(Op::SetCrop(crop))))
    }

    /// Borra todas las anotaciones (deshacible). `None` si no había ninguna.
    pub fn clear_commands(&mut self) -> Option<Change> {
        if self.commands.is_empty() {
            return None;
        }
        Some(self.perform(Op::Replace(Vec::new())))
    }

    pub fn undo(&mut self) -> Option<Change> {
        let (target, op) = self.history.pop_undo()?;
        let (inverse, change) = self.apply(op);
        self.history.redo.push((self.history.state, inverse));
        self.history.state = target;
        Some(change)
    }

    pub fn redo(&mut self) -> Option<Change> {
        let (target, op) = self.history.redo.pop()?;
        let (inverse, change) = self.apply(op);
        let previous = self.history.state;
        self.history.state = target;
        self.history.push_undo(previous, inverse);
        Some(change)
    }

    fn perform(&mut self, op: Op) -> Change {
        let (inverse, change) = self.apply(op);
        self.history.record(inverse);
        change
    }

    /// Aplica `op` moviendo los datos y devuelve su inversa. Los índices ya están validados.
    fn apply(&mut self, op: Op) -> (Op, Change) {
        self.revision += 1;
        match op {
            Op::Insert { index, cmd } => {
                self.commands.insert(index, cmd);
                (Op::Remove { index }, Change::CommandInserted(index))
            }
            Op::Remove { index } => {
                let cmd = self.commands.remove(index);
                (Op::Insert { index, cmd }, Change::CommandRemoved(index))
            }
            Op::SetCrop(crop) => (
                Op::SetCrop(mem::replace(&mut self.crop, crop)),
                Change::CropChanged,
            ),
            Op::Replace(cmds) => (
                Op::Replace(mem::replace(&mut self.commands, cmds)),
                Change::CommandsReset,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{PixelFormat, PointF, RectF};
    use crate::draw::Color;

    fn base(w: u32, h: u32) -> Arc<DecodedImage> {
        let size = Size::new(w, h);
        Arc::new(DecodedImage::new(size, PixelFormat::Rgba8, vec![0; (w * h * 4) as usize]).unwrap())
    }

    fn stroke(i: usize) -> DrawCommand {
        let x = i as f32;
        DrawCommand::Stroke {
            points: vec![
                PointF::new(x, 0.0),
                PointF::new(x, 10.0),
                PointF::new(x + 5.0, 10.0),
            ],
            width: 2.0,
            color: Color::BLACK,
        }
    }

    #[test]
    fn ten_thousand_strokes_never_copy_the_bitmap() {
        let img = base(64, 64);
        let limits = HistoryLimits {
            max_ops: 20_000,
            max_bytes: usize::MAX,
        };
        let mut doc = EditDoc::with_limits(Arc::clone(&img), limits);
        for i in 0..10_000 {
            doc.add_command(stroke(i)).unwrap();
        }
        // La pila de deshacer solo guarda índices: bytes, no kilobytes, por trazo.
        assert!(doc.history_bytes() / 10_000 <= 128, "{} B", doc.history_bytes());
        while doc.undo().is_some() {}
        assert!(doc.commands().is_empty());
        while doc.redo().is_some() {}
        assert_eq!(doc.commands().len(), 10_000);
        assert_eq!(doc.commands()[1234], stroke(1234));
        assert!(Arc::ptr_eq(doc.base(), &img));
        assert_eq!(Arc::strong_count(&img), 2, "solo el test y el documento");
        drop(doc);
        assert_eq!(Arc::strong_count(&img), 1);
    }

    #[test]
    fn new_op_after_undo_clears_redo() {
        let mut doc = EditDoc::new(base(10, 10));
        doc.add_command(stroke(0)).unwrap();
        doc.add_command(stroke(1)).unwrap();
        assert_eq!(doc.undo(), Some(Change::CommandRemoved(1)));
        assert!(doc.can_redo());
        doc.add_command(stroke(2)).unwrap();
        assert!(!doc.can_redo());
        assert_eq!(doc.commands(), &[stroke(0), stroke(2)]);
    }

    #[test]
    fn remove_and_restore_in_place() {
        let mut doc = EditDoc::new(base(10, 10));
        for i in 0..3 {
            doc.add_command(stroke(i)).unwrap();
        }
        assert_eq!(doc.remove_command(1).unwrap(), Change::CommandRemoved(1));
        assert_eq!(doc.commands(), &[stroke(0), stroke(2)]);
        assert_eq!(doc.undo(), Some(Change::CommandInserted(1)));
        assert_eq!(doc.commands(), &[stroke(0), stroke(1), stroke(2)]);
        assert!(doc.remove_command(9).is_err());
    }

    #[test]
    fn crop_is_undoable_and_full_means_none() {
        let mut doc = EditDoc::new(base(100, 50));
        let c = CropRect {
            x: 10,
            y: 5,
            w: 20,
            h: 20,
        };
        assert_eq!(doc.set_crop(Some(c)).unwrap(), Some(Change::CropChanged));
        assert_eq!(doc.set_crop(Some(c)).unwrap(), None, "sin cambio, sin historial");
        let full = CropRect::full(Size::new(100, 50));
        doc.set_crop(Some(full)).unwrap();
        assert_eq!(doc.crop(), None);
        doc.undo();
        assert_eq!(doc.crop(), Some(c));
        doc.undo();
        assert_eq!(doc.crop(), None);
        let outside = CropRect {
            x: 90,
            y: 0,
            w: 20,
            h: 10,
        };
        assert!(matches!(
            doc.set_crop(Some(outside)),
            Err(CoreError::InvalidCrop(_))
        ));
    }

    #[test]
    fn clear_and_undo_restores_everything() {
        let mut doc = EditDoc::new(base(10, 10));
        assert_eq!(doc.clear_commands(), None);
        doc.add_command(stroke(0)).unwrap();
        doc.add_command(stroke(1)).unwrap();
        assert_eq!(doc.clear_commands(), Some(Change::CommandsReset));
        assert!(doc.commands().is_empty());
        doc.undo();
        assert_eq!(doc.commands(), &[stroke(0), stroke(1)]);
        doc.redo();
        assert!(doc.commands().is_empty());
    }

    #[test]
    fn dirty_tracks_saved_state_through_undo_redo() {
        let mut doc = EditDoc::new(base(10, 10));
        assert!(!doc.is_dirty());
        doc.add_command(stroke(0)).unwrap();
        assert!(doc.is_dirty());
        doc.undo();
        assert!(!doc.is_dirty(), "de vuelta al original");
        doc.redo();
        doc.mark_saved();
        assert!(!doc.is_dirty());
        doc.add_command(stroke(1)).unwrap();
        assert!(doc.is_dirty());
        doc.undo();
        assert!(!doc.is_dirty());
        doc.undo();
        assert!(doc.is_dirty(), "antes de lo guardado");
    }

    #[test]
    fn revision_increases_on_every_change() {
        let mut doc = EditDoc::new(base(10, 10));
        let r0 = doc.revision();
        doc.add_command(stroke(0)).unwrap();
        doc.undo();
        doc.redo();
        assert_eq!(doc.revision(), r0 + 3);
    }

    #[test]
    fn limits_drop_oldest_ops() {
        let limits = HistoryLimits {
            max_ops: 3,
            max_bytes: usize::MAX,
        };
        let mut doc = EditDoc::with_limits(base(10, 10), limits);
        for i in 0..5 {
            doc.add_command(stroke(i)).unwrap();
        }
        let mut undone = 0;
        while doc.undo().is_some() {
            undone += 1;
        }
        assert_eq!(undone, 3);
        assert_eq!(doc.commands(), &[stroke(0), stroke(1)]);
        assert!(doc.is_dirty(), "el original ya no es alcanzable");
    }

    #[test]
    fn byte_limit_is_enforced() {
        let limits = HistoryLimits {
            max_ops: usize::MAX,
            max_bytes: 4096,
        };
        let mut doc = EditDoc::with_limits(base(10, 10), limits);
        let big = DrawCommand::Rect {
            rect: RectF::new(0.0, 0.0, 5.0, 5.0),
            stroke: None,
            fill: Some(Color::WHITE),
        };
        for _ in 0..200 {
            doc.add_command(big.clone()).unwrap();
        }
        assert!(doc.history_bytes() <= 4096);
        // Borrar todo guarda los 200 comandos en la pila: supera el tope por sí
        // sola, así que se descarta todo lo anterior pero ella se conserva.
        doc.clear_commands();
        assert!(doc.history_bytes() > 4096);
        assert_eq!(doc.undo(), Some(Change::CommandsReset));
        assert_eq!(doc.commands().len(), 200);
        assert!(!doc.can_undo());
    }

    #[test]
    fn invalid_command_is_rejected() {
        let mut doc = EditDoc::new(base(10, 10));
        let bad = DrawCommand::Stroke {
            points: vec![],
            width: 1.0,
            color: Color::BLACK,
        };
        assert!(doc.add_command(bad).is_err());
        assert!(!doc.can_undo());
    }
}
