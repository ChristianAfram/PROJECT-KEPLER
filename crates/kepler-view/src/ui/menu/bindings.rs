//! Every action with its key, to be changed.

use bevy::prelude::*;

use crate::keys::{Act, Keys, key_name};
use crate::ui::theme;

use super::view::{self, add, button, row, sized_button, text};
use super::{Do, Menu};

pub(super) fn page(world: &mut World) {
    let keys = world.resource::<Keys>().clone();
    let menu = world.resource::<Menu>();
    let (waiting, refused) = (menu.waiting, menu.refused.clone());
    let (body, foot) = view::page(world, "Keys");
    button(world, foot, Do::UsualKeys, "Usual keys");
    // Below the list, where it is seen however far the list is scrolled.
    match (waiting, refused) {
        (Some(act), _) => {
            let words = format!(
                "Press a key for \"{}\". Escape keeps the old one.",
                act.words()
            );
            text(world, foot, words, theme::BODY, theme::ACTIVE);
        }
        (None, Some(why)) => {
            text(world, foot, why, theme::BODY, theme::BAD);
        }
        (None, None) => {}
    }
    for &act in Act::ALL {
        let line = add(
            world,
            body,
            Node {
                flex_shrink: 0.0,
                justify_content: JustifyContent::SpaceBetween,
                ..row(10.0)
            },
        );
        text(world, line, act.words(), theme::BODY, theme::INK);
        let key = if waiting == Some(act) {
            "..."
        } else {
            key_name(keys.of(act))
        };
        sized_button(world, line, Do::Rebind(act), key, theme::BODY, px(150));
    }
}
