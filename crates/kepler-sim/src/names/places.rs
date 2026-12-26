//! What a village is called: after those who founded it, in the tongue of their people,
//! and often by what the place has or by why they came.
//!
//! The words sound like those of peoples who live in such lands, as the names of
//! people do.

use super::Names;
use crate::coarse::found::Why;
use crate::homeland::Homeland;
use crate::planet::sites::Reason;

/// Words that go with a family's or a founder's name, which stands for `{}`.
type Words = &'static [&'static str];

struct Tongue {
    /// By [`Reason::ALL`].
    ground: [Words; 7],
    /// By [`Why::ALL`].
    why: [Words; 5],
}

const VALLEY: Tongue = Tongue {
    ground: [
        &["{} Water", "{} Beck"],
        &["{} Field", "{} Acre"],
        &["{} Wood", "{} Shaw"],
        &["{} Haven", "{} Strand"],
        &["{} Ford", "{} Bridge"],
        &["{} Hill"],
        &["{} Moor"],
    ],
    why: [
        &["Far {}", "{} Hope"],
        &["Lone {}", "{} Parting"],
        &["New {}", "Little {}"],
        &["Upper {}", "Nether {}"],
        &["Fair {}", "{} Garden"],
    ],
};

const DESERT: Tongue = Tongue {
    ground: [
        &["Ain {}", "Tala {}"],
        &["Jnan {}", "Feddan {}"],
        &["Ghaba {}"],
        &["Mersa {}", "Sahel {}"],
        &["Oued {}", "Tizi {}"],
        &["Jebel {}"],
        &["Erg {}"],
    ],
    why: [
        &["Bir {}", "Agadir {}"],
        &["Ksar {}", "Borj {}"],
        &["Beni {}", "Douar {}"],
        &["Ait {}", "Dar {}"],
        &["Riad {}", "Wahat {}"],
    ],
};

const WOODS: Tongue = Tongue {
    ground: [
        &["{} Woda", "{} Upe"],
        &["{} Pole", "{} Lauk"],
        &["{} Bor", "{} Las"],
        &["{} Port", "{} Osta"],
        &["{} Brod", "{} Most"],
        &["{} Gora"],
        &["{} Kamien"],
    ],
    why: [
        &["Daleki {}", "{} Dal"],
        &["Inny {}", "{} Wola"],
        &["Nowy {}", "Maly {}"],
        &["Gorny {}", "Dolny {}"],
        &["Dobry {}", "Jasny {}"],
    ],
};

const SNOW: Tongue = Tongue {
    ground: [
        &["{} Joki", "{} Vesi"],
        &["{} Pelto", "{} Niitty"],
        &["{} Salo", "{} Metsa"],
        &["{} Satama", "{} Lahti"],
        &["{} Salmi", "{} Silta"],
        &["{} Tunturi"],
        &["{} Kivi"],
    ],
    why: [
        &["Kauko {}", "{} Toivo"],
        &["Oma {}", "{} Raja"],
        &["Uusi {}", "Pikku {}"],
        &["Yla {}", "Ala {}"],
        &["Hyva {}", "Kulta {}"],
    ],
};

/// What bears on the name of a village.
pub(crate) struct Naming<'a> {
    /// The land of the village they come from, or of the first ones.
    pub from: Homeland,
    /// The founders in their order, given name and surname.
    pub founders: Vec<(&'a str, &'a str)>,
    pub why: Option<Why>,
    /// What speaks for the place, the weightiest first.
    pub ground: Vec<Reason>,
    /// Settles what is left open.
    pub dice: u64,
}

impl Naming<'_> {
    /// Names that suit, the best first. There is no end to them.
    pub fn suggested(&self) -> impl Iterator<Item = String> + use<> {
        let leader = self.founders.first().map(|f| f.1);
        let family = |land: Homeland| Names::of(land).surnames;
        let theirs = |land: &Homeland| leader.is_some_and(|l| family(*land).contains(&l));
        // A family keeps the names of its people wherever it goes.
        let people = Homeland::ALL.into_iter().find(theirs).unwrap_or(self.from);
        let tongue = match people {
            Homeland::Valley => &VALLEY,
            Homeland::Desert => &DESERT,
            Homeland::Woods => &WOODS,
            Homeland::Snow => &SNOW,
        };

        let mut after: Vec<String> = Vec::new();
        let given = self.founders.iter().map(|f| f.0);
        let names = self.founders.iter().map(|f| f.1).chain(given);
        // Of the founders of the first villages nobody knows the names.
        let known = family(people);
        let unknown = self.founders.is_empty().then(|| {
            let from = (self.dice >> 32) as usize % known.len();
            known[from..].iter().chain(&known[..from]).copied()
        });
        for name in names.chain(unknown.into_iter().flatten()) {
            if !after.iter().any(|a| a == name) {
                after.push(name.to_string());
            }
        }

        let ground = self
            .ground
            .iter()
            .take(2)
            .map(|r| tongue.ground[*r as usize]);
        let why = self.why.map(|w| tongue.why[w as usize]);
        let words = why.into_iter().chain(ground).flatten();
        let mut words: Vec<&str> = ["{}"].into_iter().chain(words.copied()).collect();
        let turn = self.dice as u32 as usize % words.len();
        words.rotate_left(turn);

        let last = after[0].clone();
        let all = after.into_iter().flat_map(move |name| {
            let with = |w: &&str| !w.contains(&name) && !name.contains(w.replace("{}", "").trim());
            let fits = |w: &&str| *w == "{}" || with(w);
            let made: Vec<String> = (words.iter().filter(|w| fits(w)))
                .map(|w| w.replace("{}", &name))
                .collect();
            made
        });
        all.chain((2u32..).map(move |n| format!("{last} {n}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naming(dice: u64) -> Naming<'static> {
        Naming {
            from: Homeland::Desert,
            founders: vec![("Greta", "Holm"), ("Ada", "Holm"), ("Finn", "Fell")],
            why: Some(Why::Hunger),
            ground: vec![Reason::Harbour, Reason::Soil, Reason::Wood],
            dice,
        }
    }

    #[test]
    fn a_family_keeps_its_tongue_in_another_land() {
        let all: Vec<String> = naming(0).suggested().take(45).collect();
        assert_eq!(all[..3], ["Holm", "Far Holm", "Holm Hope"]);
        assert!(all.contains(&"Fell Haven".to_string()));
        assert!(all.contains(&"Greta Field".to_string()));
        assert!(!all.iter().any(|n| n.contains("Wood") || n.contains("Ain")));
        // When all are taken they are numbered, without end.
        assert_eq!(all[44], "Holm 11", "{all:?}");
        let turned: Vec<String> = naming(3).suggested().take(1).collect();
        assert_eq!(turned, ["Holm Haven"]);
    }

    #[test]
    fn the_first_villages_have_names_of_their_land() {
        for (land, name) in [(Homeland::Snow, "Snow"), (Homeland::Woods, "Woods")] {
            let naming = Naming {
                from: land,
                founders: Vec::new(),
                why: None,
                ground: vec![Reason::Water],
                dice: 5 << 32,
            };
            let first = naming.suggested().next().unwrap();
            assert_eq!(first, Names::of(land).surnames[5], "{name}");
        }
    }

    /// The font of the map has these letters only.
    #[test]
    fn all_words_are_plain_letters() {
        for tongue in [VALLEY, DESERT, WOODS, SNOW] {
            for word in tongue.ground.iter().chain(&tongue.why).flat_map(|w| *w) {
                let plain = word.replacen("{}", "", 1);
                assert!(plain != *word && plain.trim() == plain.trim_matches(' '));
                assert!(plain.chars().all(|c| c.is_ascii_alphabetic() || c == ' '));
            }
        }
    }
}
