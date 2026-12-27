//! What people are called, by the land they are born in or first come to. A
//! family keeps its name on the road, and children born after it are called as
//! people are where they are born.
//!
//! The lists sound like peoples who live in such lands. They stand for no real one.

pub(crate) mod places;

use crate::homeland::Homeland;

pub struct Names {
    pub female: &'static [&'static str],
    pub male: &'static [&'static str],
    pub surnames: &'static [&'static str],
}

impl Names {
    pub fn of(land: Homeland) -> &'static Self {
        match land {
            Homeland::Valley => &VALLEY,
            Homeland::Desert => &DESERT,
            Homeland::Woods => &WOODS,
            Homeland::Snow => &SNOW,
        }
    }

    /// Of all lands in version 1.0.
    pub fn of_old() -> &'static Self {
        &VALLEY
    }

    fn lists(&self) -> [&'static [&'static str]; 3] {
        [self.female, self.male, self.surnames]
    }

    /// The name that stands in `other` where `name` stands here, if it does.
    pub fn in_other(&self, name: &str, other: &Self) -> Option<&'static str> {
        let mut lists = self.lists().into_iter().zip(other.lists());
        lists.find_map(|(from, to)| Some(to[from.iter().position(|n| *n == name)?]))
    }
}

/// Also those of every land in version 1.0.
const VALLEY: Names = Names {
    female: &[
        "Ada", "Agnes", "Alba", "Anwen", "Astrid", "Beatrix", "Berta", "Brisa", "Cecily", "Clara",
        "Dagny", "Della", "Edda", "Edith", "Elin", "Elsbeth", "Emma", "Esme", "Freya", "Greta",
        "Gwen", "Hanna", "Hedda", "Helga", "Ida", "Ilse", "Inga", "Iris", "Isolde", "Johanna",
        "Kaja", "Karin", "Lena", "Linnea", "Liv", "Mabel", "Maren", "Marta", "Maud", "Mila",
        "Nora", "Oda", "Petra", "Ragna", "Rosa", "Runa", "Sanna", "Signe", "Sunniva", "Thea",
        "Tilda", "Una", "Vera", "Wilma", "Ylva",
    ],
    male: &[
        "Aldo", "Alvin", "Anders", "Arne", "Askel", "Bertil", "Bjorn", "Bram", "Caspar", "Conrad",
        "Dag", "Edmund", "Einar", "Emil", "Erik", "Falk", "Finn", "Folke", "Garrick", "Gregor",
        "Gunnar", "Hakon", "Hans", "Harald", "Henrik", "Hugo", "Ivar", "Jakob", "Joren", "Karl",
        "Kasper", "Kjell", "Lars", "Leif", "Loden", "Magnus", "Matthis", "Nils", "Odd", "Olaf",
        "Oskar", "Otto", "Piet", "Ragnar", "Roald", "Rolf", "Sander", "Sigurd", "Stellan", "Sven",
        "Tor", "Ulrik", "Valdemar", "Viggo", "Willem",
    ],
    surnames: &[
        "Aldermoor",
        "Ashford",
        "Barrow",
        "Birkeland",
        "Blackwood",
        "Brandt",
        "Brook",
        "Calder",
        "Carr",
        "Cobb",
        "Croft",
        "Dahl",
        "Dunmore",
        "Eklund",
        "Fairlie",
        "Fell",
        "Fenner",
        "Fjeld",
        "Garth",
        "Glover",
        "Greave",
        "Hale",
        "Harrow",
        "Hawthorn",
        "Heath",
        "Holm",
        "Holt",
        "Hurst",
        "Ivers",
        "Kettle",
        "Kvist",
        "Langley",
        "Lind",
        "Lund",
        "Marsh",
        "Mercer",
        "Millward",
        "Moen",
        "Nordby",
        "Oakes",
        "Orchard",
        "Pell",
        "Quist",
        "Reed",
        "Ridley",
        "Rowan",
        "Sandvik",
        "Sorrel",
        "Stone",
        "Strand",
        "Tarn",
        "Thorne",
        "Tolliver",
        "Vance",
        "Wade",
        "Weir",
        "Westby",
        "Wold",
        "Wren",
        "Yarrow",
    ],
};

/// As in the oases of the Sahara.
const DESERT: Names = Names {
    female: &[
        "Aicha", "Aldjia", "Amina", "Anya", "Badia", "Baya", "Chabha", "Chafia", "Dahbia", "Damya",
        "Daouia", "Djamila", "Dihya", "Fadma", "Farida", "Fatma", "Ghania", "Habiba", "Halima",
        "Izza", "Kahina", "Kella", "Khadija", "Lalla", "Lila", "Lounja", "Malika", "Markunda",
        "Mennana", "Mina", "Nadia", "Naima", "Nedjma", "Nouara", "Numidia", "Ouarda", "Rahma",
        "Sadia", "Safia", "Saliha", "Sekkura", "Silya", "Taous", "Tadla", "Tafat", "Tamilla",
        "Tanit", "Taziri", "Tinhinan", "Titrit", "Tiziri", "Yamina", "Yelli", "Zahra", "Zineb",
    ],
    male: &[
        "Adan", "Aderfi", "Agizul", "Akli", "Aksil", "Amastan", "Amayas", "Amellal", "Amestan",
        "Amnay", "Anaruz", "Anir", "Areski", "Asafu", "Atlas", "Ayrad", "Badis", "Belaid",
        "Boujemaa", "Brahim", "Dahman", "Ferhat", "Ghilas", "Gaya", "Hammou", "Idir", "Ifer",
        "Izem", "Izri", "Jugurtha", "Kaci", "Lahcen", "Lounes", "Massin", "Mazigh", "Meddur",
        "Mennad", "Mezian", "Mohand", "Moussa", "Muluk", "Nabil", "Omar", "Ouali", "Said", "Salem",
        "Sifax", "Tariq", "Udad", "Usem", "Yani", "Yedder", "Yuba", "Yufitran", "Ziri",
    ],
    surnames: &[
        "Abaraz", "Adrar", "Afra", "Aghilas", "Agdal", "Aglif", "Akerbous", "Amazir", "Amerdil",
        "Amezwar", "Amrane", "Anfous", "Anzar", "Argaz", "Asfalu", "Assif", "Azemmur", "Azrou",
        "Baghdur", "Bouzid", "Dadda", "Demnat", "Fezzan", "Figuig", "Ghardai", "Hamdis", "Idles",
        "Ighil", "Imlil", "Imsouane", "Iznaten", "Kerkour", "Maghras", "Medrar", "Mzab", "Nekhla",
        "Ougdal", "Oumlil", "Ourika", "Rissani", "Sefrou", "Tagant", "Taghit", "Tahala",
        "Tamezret", "Tamri", "Tarudant", "Tassili", "Tazarin", "Telouet", "Tidikelt", "Timgad",
        "Tinerhir", "Tissint", "Touggar", "Wargla", "Yefren", "Zagora", "Zerhoun", "Ziz",
    ],
};

/// As between the Baltic and the Bug.
const WOODS: Names = Names {
    female: &[
        "Agnieszka",
        "Aldona",
        "Alina",
        "Aniela",
        "Asta",
        "Audra",
        "Austeja",
        "Bogna",
        "Bozena",
        "Dalia",
        "Daina",
        "Danuta",
        "Dobrawa",
        "Egle",
        "Gabija",
        "Gintare",
        "Halina",
        "Hanka",
        "Ieva",
        "Ilze",
        "Irena",
        "Jadwiga",
        "Jagna",
        "Jolanta",
        "Jurga",
        "Kalina",
        "Kinga",
        "Lada",
        "Laima",
        "Laura",
        "Ludmila",
        "Malwina",
        "Marzena",
        "Milda",
        "Mira",
        "Nijole",
        "Olga",
        "Radka",
        "Rasa",
        "Ruta",
        "Saule",
        "Skaidra",
        "Slawa",
        "Ugne",
        "Ula",
        "Vaiva",
        "Vesna",
        "Vida",
        "Vilte",
        "Wanda",
        "Wiera",
        "Zivile",
        "Zlata",
        "Zofia",
        "Zuzanna",
    ],
    male: &[
        "Algis",
        "Andrius",
        "Arvydas",
        "Audrius",
        "Bogdan",
        "Boleslaw",
        "Boris",
        "Bronius",
        "Casimir",
        "Czeslaw",
        "Dainis",
        "Dalius",
        "Darius",
        "Dobromir",
        "Domantas",
        "Eryk",
        "Gintaras",
        "Ignacy",
        "Igor",
        "Imants",
        "Jacek",
        "Janis",
        "Jaromir",
        "Jonas",
        "Juris",
        "Jurgis",
        "Kestutis",
        "Kazimir",
        "Laimonas",
        "Lech",
        "Leszek",
        "Linas",
        "Marek",
        "Mikolas",
        "Milan",
        "Mindaugas",
        "Miroslaw",
        "Oleg",
        "Povilas",
        "Radomir",
        "Raimis",
        "Rimas",
        "Romuald",
        "Saulius",
        "Slawomir",
        "Stanis",
        "Tadeusz",
        "Tomas",
        "Valdis",
        "Vilius",
        "Vytas",
        "Wit",
        "Zbigniew",
        "Zenon",
        "Zygmunt",
    ],
    surnames: &[
        "Avizien", "Balandis", "Baranek", "Berzin", "Bielski", "Bobrowa", "Bukas", "Cisowa",
        "Debski", "Dunaj", "Eglit", "Gaida", "Gluszec", "Grabow", "Grzyb", "Jaworek", "Jodla",
        "Kalnin", "Karklin", "Klevas", "Klon", "Kowal", "Krumin", "Krzak", "Lapinas", "Laskow",
        "Lazdin", "Lesny", "Liepa", "Lipka", "Lisowa", "Lozin", "Medin", "Miskinis", "Modrzew",
        "Olsza", "Osinski", "Ozolin", "Paprot", "Pusza", "Olchow", "Sakalas", "Sosna", "Stirna",
        "Strazdas", "Sudar", "Swierk", "Topola", "Uosis", "Vanag", "Vilkas", "Vitols", "Wierzba",
        "Wilczek", "Wrona", "Zajac", "Zalesie", "Zemgal", "Zubrow", "Zvirblis",
    ],
};

/// As in Lapland.
const SNOW: Names = Names {
    female: &[
        "Aila", "Aili", "Aino", "Aliisa", "Anneli", "Ansa", "Biret", "Eeva", "Eila", "Elle",
        "Ellen", "Elna", "Hanne", "Helmi", "Hilja", "Hilla", "Ilma", "Ilta", "Inari", "Inkeri",
        "Irja", "Jaana", "Kaarina", "Kaisa", "Katri", "Kerttu", "Kirste", "Kukka", "Lahja",
        "Lempi", "Lumi", "Maarit", "Mielikki", "Minna", "Oili", "Outi", "Paivi", "Pirjo", "Raija",
        "Raili", "Rauni", "Riitta", "Risten", "Saara", "Saimi", "Sari", "Siiri", "Sirkka", "Sisko",
        "Suvi", "Tuuli", "Tyyne", "Venla", "Vieno", "Vuokko",
    ],
    male: &[
        "Aapo", "Aatu", "Ahti", "Aikio", "Aimo", "Aslak", "Eero", "Eino", "Ensio", "Esko", "Hannu",
        "Heikki", "Ilkka", "Ilmari", "Isko", "Issat", "Jaakko", "Jalmari", "Jarmo", "Jorma",
        "Jouni", "Juhani", "Kaapo", "Kalevi", "Kauko", "Klemet", "Lauri", "Mahtte", "Matti",
        "Mikkel", "Nilla", "Oiva", "Olli", "Onni", "Otso", "Paavo", "Pekka", "Pentti", "Rauno",
        "Reijo", "Risto", "Sakari", "Sampo", "Seppo", "Sulo", "Taavi", "Taisto", "Tapio", "Tauno",
        "Toivo", "Unto", "Urho", "Vaino", "Veikko", "Yrjo",
    ],
    surnames: &[
        "Aalto",
        "Ahola",
        "Alanen",
        "Aska",
        "Eira",
        "Haapala",
        "Halla",
        "Halonen",
        "Hanki",
        "Harju",
        "Heinonen",
        "Hiekka",
        "Hirvi",
        "Honka",
        "Huurre",
        "Jokela",
        "Jarvi",
        "Kaamos",
        "Kallio",
        "Kangas",
        "Karhu",
        "Kaski",
        "Kataja",
        "Kivela",
        "Korpi",
        "Koski",
        "Kuusela",
        "Laakso",
        "Laine",
        "Lampi",
        "Lehto",
        "Lumme",
        "Lunta",
        "Maki",
        "Metsala",
        "Myrsky",
        "Niemi",
        "Nurmi",
        "Oksala",
        "Outakoski",
        "Paju",
        "Pohja",
        "Poro",
        "Pyry",
        "Rautio",
        "Revontuli",
        "Routa",
        "Ruska",
        "Saari",
        "Salo",
        "Sarala",
        "Suoma",
        "Susi",
        "Talvi",
        "Tunturi",
        "Utsjoki",
        "Valkea",
        "Vaara",
        "Vesala",
        "Virta",
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Lists of one length take the same dice, so a world differs from one of
    /// version 1.0 in its names only. No name twice, so that `in_other` is sure.
    #[test]
    fn lists_are_as_long_as_each_other_and_share_no_name() {
        let mut seen = BTreeSet::new();
        for land in Homeland::ALL {
            let names = Names::of(land);
            assert_eq!(
                names.lists().map(<[_]>::len),
                Names::of_old().lists().map(<[_]>::len),
                "{land}"
            );
            for name in names.lists().into_iter().flatten() {
                assert!(seen.insert(*name), "{land}: {name} twice");
                assert!(name.chars().all(|c| c.is_ascii_alphabetic()), "{name}");
            }
        }
    }
}
