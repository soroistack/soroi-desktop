use eframe::egui::Ui;

use super::{card, chips, info_row, label, note};
use crate::app::App;
use crate::theme::Theme;
use crate::theme::parts::Icon;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(m) = app.snap.as_ref().and_then(|s| s.memory) else { return };
    card(ui, t, Icon::Memory, "Memory", "Linux packs memory you do not use right now (zram)", |ui| {
        info_row(ui, t, "In use", &format!("{:.1} of {:.1} GB", m.used_gb, m.total_gb), None);
        info_row(ui, t, "Packed", &format!("{:.1} GB takes {:.1} GB", m.swapped_gb, m.packed_gb), None);
        let changed = app.live().is_some_and(|l| l.zram_tuned != app.draft.zram_tuned);
        label(ui, t, "When memory fills up", changed.then_some("changed"));
        let tuned = app.draft.zram_tuned;
        if let Some(i) = chips(ui, t, &[("Kernel default".to_string(), !tuned), ("Pack earlier".to_string(), tuned)], app.busy.is_none()) {
            app.draft.zram_tuned = i == 1;
        }
        note(ui, t, "The default is made for swap on a disk. Pack earlier keeps more room for files and builds.", None);
    });
}
