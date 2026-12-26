//! What the keys do. Every action has a key, the player can move it to another,
//! and the help is written from this list, so it cannot be wrong.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

macro_rules! acts {
    ($($act:ident $key:ident $also:expr, $words:literal;)*) => {
        /// Something a key does while the world is played.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Act { $($act),* }

        impl Act {
            pub const ALL: &'static [Self] = &[$(Self::$act),*];

            pub fn words(self) -> &'static str {
                match self { $(Self::$act => $words),* }
            }

            /// The key it has until the player moves it.
            pub fn usual(self) -> KeyCode {
                match self { $(Self::$act => KeyCode::$key),* }
            }

            /// A second key that always works.
            fn also(self) -> Option<KeyCode> {
                match self { $(Self::$act => $also),* }
            }
        }
    };
}

acts! {
    Forward KeyW Some(KeyCode::ArrowUp), "Move forward";
    Back KeyS Some(KeyCode::ArrowDown), "Move back";
    Left KeyA Some(KeyCode::ArrowLeft), "Move left";
    Right KeyD Some(KeyCode::ArrowRight), "Move right";
    TurnLeft KeyQ None, "Turn left";
    TurnRight KeyE None, "Turn right";
    Rise KeyR None, "Look from higher up";
    Sink KeyF None, "Look from lower down";
    Closer PageUp None, "Come closer";
    Away PageDown None, "Go further away";
    Village Home None, "Go to the village";
    Wide End None, "See the whole land";
    Pause Space None, "Stop time, let it run";
    Speed1 Digit1 Some(KeyCode::Numpad1), "Time at 1x";
    Speed2 Digit2 Some(KeyCode::Numpad2), "Time at 5x";
    Speed3 Digit3 Some(KeyCode::Numpad3), "Time at 25x";
    Speed4 Digit4 Some(KeyCode::Numpad4), "Time at 100x";
    Land1 F1 None, "Go to the valley";
    Land2 F2 None, "Go to the desert";
    Land3 F3 None, "Go to the woods";
    Land4 F4 None, "Go to the snow";
    Map KeyM None, "Map of the lands and roads";
    Chronicle KeyC None, "Chronicle and aims";
    Stories KeyT None, "Stories of the people";
    Follow KeyG None, "Go along with who is selected";
    LeaveLife KeyL None, "Leave the life you live";
    Bare KeyU None, "Hide or show the panels";
    Picture KeyP None, "Take a picture";
    Save F6 None, "Save the world";
    Quality F5 None, "Quality of the picture";
    Help KeyH None, "Help";
}

/// Keys that can be given to an action, as they are called on the screen: by
/// their place on an American keyboard, which the help says.
/// Escape is not among them: it always leads out.
const NAMED: [(KeyCode, &str); 78] = {
    use KeyCode::*;
    [
        (KeyA, "A"),
        (KeyB, "B"),
        (KeyC, "C"),
        (KeyD, "D"),
        (KeyE, "E"),
        (KeyF, "F"),
        (KeyG, "G"),
        (KeyH, "H"),
        (KeyI, "I"),
        (KeyJ, "J"),
        (KeyK, "K"),
        (KeyL, "L"),
        (KeyM, "M"),
        (KeyN, "N"),
        (KeyO, "O"),
        (KeyP, "P"),
        (KeyQ, "Q"),
        (KeyR, "R"),
        (KeyS, "S"),
        (KeyT, "T"),
        (KeyU, "U"),
        (KeyV, "V"),
        (KeyW, "W"),
        (KeyX, "X"),
        (KeyY, "Y"),
        (KeyZ, "Z"),
        (Digit0, "0"),
        (Digit1, "1"),
        (Digit2, "2"),
        (Digit3, "3"),
        (Digit4, "4"),
        (Digit5, "5"),
        (Digit6, "6"),
        (Digit7, "7"),
        (Digit8, "8"),
        (Digit9, "9"),
        (F1, "F1"),
        (F2, "F2"),
        (F3, "F3"),
        (F4, "F4"),
        (F5, "F5"),
        (F6, "F6"),
        (F7, "F7"),
        (F8, "F8"),
        (F9, "F9"),
        (F10, "F10"),
        (F11, "F11"),
        (F12, "F12"),
        (Space, "Space"),
        (Tab, "Tab"),
        (Enter, "Enter"),
        (Backspace, "Backspace"),
        (Insert, "Insert"),
        (Delete, "Delete"),
        (Home, "Home"),
        (End, "End"),
        (PageUp, "Page up"),
        (PageDown, "Page down"),
        (Minus, "Minus"),
        (Equal, "Equals"),
        (BracketLeft, "Left bracket"),
        (BracketRight, "Right bracket"),
        (Semicolon, "Semicolon"),
        (Quote, "Quote"),
        (Backquote, "Backquote"),
        (Backslash, "Backslash"),
        (Comma, "Comma"),
        (Period, "Full stop"),
        (Slash, "Slash"),
        (ShiftLeft, "Left shift"),
        (ShiftRight, "Right shift"),
        (ControlLeft, "Left ctrl"),
        (ControlRight, "Right ctrl"),
        (AltLeft, "Left alt"),
        (AltRight, "Right alt"),
        (Numpad0, "Numpad 0"),
        (NumpadAdd, "Numpad plus"),
        (NumpadSubtract, "Numpad minus"),
    ]
};

pub fn key_name(key: KeyCode) -> &'static str {
    NAMED.iter().find(|n| n.0 == key).map_or("?", |n| n.1)
}

pub fn key_called(name: &str) -> Option<KeyCode> {
    NAMED.iter().find(|n| n.1 == name).map(|n| n.0)
}

/// Which key each action has now.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct Keys(Vec<KeyCode>);

impl Default for Keys {
    fn default() -> Self {
        Self(Act::ALL.iter().map(|act| act.usual()).collect())
    }
}

impl Keys {
    pub fn of(&self, act: Act) -> KeyCode {
        self.0[act as usize]
    }

    /// All keys at once, one per action in order. A list in which a key would
    /// do two things is refused.
    pub(crate) fn replace(&mut self, keys: Vec<KeyCode>) {
        let wanted = Self(keys);
        let clash = |act: &Act| {
            let others = Act::ALL.iter().filter(|other| *other != act);
            others.into_iter().any(|other| {
                wanted.of(*other) == wanted.of(*act) || other.also() == Some(wanted.of(*act))
            })
        };
        if wanted.0.len() == Act::ALL.len() && !Act::ALL.iter().any(clash) {
            *self = wanted;
        }
    }

    /// Who else would answer to `key`.
    pub fn holder(&self, key: KeyCode) -> Option<Act> {
        let all = Act::ALL.iter().copied();
        all.into_iter()
            .find(|act| self.of(*act) == key || act.also() == Some(key))
    }

    /// Give `key` to `act`. `Err` names the action that has it already, or is
    /// `None` when that key cannot be used.
    pub fn give(&mut self, act: Act, key: KeyCode) -> Result<(), Option<Act>> {
        match self.holder(key) {
            Some(other) if other != act => Err(Some(other)),
            _ if !NAMED.iter().any(|n| n.0 == key) => Err(None),
            _ => {
                self.0[act as usize] = key;
                Ok(())
            }
        }
    }
}

/// What the player's keys ask for.
#[derive(SystemParam)]
pub struct Acts<'w> {
    input: Res<'w, ButtonInput<KeyCode>>,
    keys: Option<Res<'w, Keys>>,
    clicked: Option<Res<'w, Clicked>>,
}

/// The action whose button was clicked in this frame: as good as its key.
#[derive(Resource, Default)]
pub struct Clicked(pub Option<Act>);

impl Clicked {
    pub(crate) fn clear(mut clicked: ResMut<Self>) {
        if clicked.0.is_some() {
            clicked.0 = None;
        }
    }
}

/// What moves the camera while its key is held. A page over the world takes
/// these, or the picture behind it would wander off.
pub const CAMERA: [Act; 12] = [
    Act::Forward,
    Act::Back,
    Act::Left,
    Act::Right,
    Act::TurnLeft,
    Act::TurnRight,
    Act::Rise,
    Act::Sink,
    Act::Closer,
    Act::Away,
    Act::Village,
    Act::Wide,
];

impl Acts<'_> {
    pub fn key(&self, act: Act) -> KeyCode {
        self.keys.as_ref().map_or(act.usual(), |keys| keys.of(act))
    }

    pub fn just(&self, act: Act) -> bool {
        self.clicked.as_ref().is_some_and(|c| c.0 == Some(act))
            || self.input.just_pressed(self.key(act))
            || act.also().is_some_and(|k| self.input.just_pressed(k))
    }

    pub fn held(&self, act: Act) -> bool {
        self.input.pressed(self.key(act)) || act.also().is_some_and(|k| self.input.pressed(k))
    }

    /// 1, 0 or -1.
    pub fn axis(&self, plus: Act, minus: Act) -> f32 {
        f32::from(self.held(plus)) - f32::from(self.held(minus))
    }

    pub fn escape(&self) -> bool {
        self.input.just_pressed(KeyCode::Escape)
    }

    pub fn name(&self, act: Act) -> &'static str {
        key_name(self.key(act))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_key_of_its_own_with_a_name() {
        let keys = Keys::default();
        for act in Act::ALL {
            assert_eq!(keys.holder(keys.of(*act)), Some(*act), "{act:?}");
            let name = key_name(keys.of(*act));
            assert_eq!(key_called(name), Some(keys.of(*act)), "{act:?}");
            assert!(!act.words().is_empty());
        }
    }

    #[test]
    fn a_key_is_never_given_twice() {
        let mut keys = Keys::default();
        assert_eq!(keys.give(Act::Map, KeyCode::KeyW), Err(Some(Act::Forward)));
        assert_eq!(
            keys.give(Act::Map, KeyCode::ArrowUp),
            Err(Some(Act::Forward))
        );
        assert_eq!(keys.give(Act::Map, KeyCode::Escape), Err(None));
        assert_eq!(keys.give(Act::Map, KeyCode::KeyN), Ok(()));
        assert_eq!(keys.holder(KeyCode::KeyM), None);
        assert_eq!(keys.give(Act::Help, KeyCode::KeyM), Ok(()));
    }
}
