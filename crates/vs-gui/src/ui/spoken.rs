//! What screen readers say of what is hidden. They would pass over the dots that keep its place, or count them.

use eframe::egui::accesskit::Role;
use eframe::egui::{FullOutput, Plugin};

use vs_core::{Phrase, phrase};

use crate::format::own::MASK;

/// Says it in a word, wherever the dots are in the name of something.
pub struct Spoken;

const WORD: Phrase = phrase("숨김", "hidden");

impl Plugin for Spoken {
    fn debug_name(&self) -> &'static str {
        "spoken"
    }

    fn output_hook(&mut self, output: &mut FullOutput) {
        let Some(update) = &mut output.platform_output.accesskit_update else {
            return;
        };
        for (_, node) in &mut update.nodes {
            // What is being typed, which has the lengths of its letters with it.
            if node.role() == Role::TextRun {
                continue;
            }
            let word = |text: &str| text.contains(MASK).then(|| text.replace(MASK, &WORD));
            if let Some(label) = node.label().and_then(word) {
                node.set_label(label);
            }
            if let Some(value) = node.value().and_then(word) {
                node.set_value(value);
            }
        }
    }
}
