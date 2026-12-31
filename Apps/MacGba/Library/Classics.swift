import Foundation

/// MacGba's Top 25: what to look out on your shelves. It's a guide, not
/// a shop: each lights up when your own copy of it is in the library.
struct Classic: Identifiable, Hashable {
    let rank: Int
    let title: String
    let year: Int
    let developer: String
    let genre: String
    let blurb: String
    /// What else it's been called: elsewhere, or by its own cartridge.
    var also: [String] = []
    let hue: Double
    /// Something worth knowing first.
    var note: String?
    var id: Int { rank }

    private static func plain(_ s: String) -> String { s.lowercased().replacingOccurrences(of: "&", with: "and").filter { $0.isLetter || $0.isNumber } }
    private static let byName: [String: Classic] = Dictionary(all.flatMap { c in ([c.title] + c.also).map { (plain($0), c) } }, uniquingKeysWith: { a, _ in a })

    /// By a file's name, or by what the cartridge calls itself.
    static func matching(title: String, header: String?) -> Classic? {
        byName[plain(title)] ?? header.flatMap { byName[plain($0)] }
    }

    static let all: [Classic] = [
        .init(rank: 1, title: "Metroid Fusion", year: 2002, developer: "Nintendo", genre: "Exploration", blurb: "Something that looks just like you is walking about the station, and it’s better armed. Hide.", also: ["METROID4USA", "METROID4EUR", "Metroid 4"], hue: 0.55),
        .init(rank: 2, title: "Advance Wars", year: 2001, developer: "Intelligent Systems", genre: "Strategy", blurb: "Little tanks, bright islands, and one more turn until two in the morning. It’s gentle about teaching you, and then it isn’t gentle.", also: ["ADVANCEWARS"], hue: 0.02),
        .init(rank: 3, title: "Castlevania: Aria of Sorrow", year: 2003, developer: "Konami", genre: "Exploration", blurb: "Every monster in the castle has a soul, and you can wear it. The best of the three on here, and that’s saying something.", also: ["Castlevania - Aria of Sorrow", "CASTLEVANIA2", "Castlevania"], hue: 0.76),
        .init(rank: 4, title: "The Legend of Zelda: The Minish Cap", year: 2004, developer: "Capcom", genre: "Action adventure", blurb: "Shrink to the size of a thumbnail, and the kitchen’s a kingdom. Raindrops are a hazard.", also: ["Legend of Zelda, The - The Minish Cap", "The Legend of Zelda - The Minish Cap", "GBAZELDA MC"], hue: 0.33),
        .init(rank: 5, title: "Golden Sun", year: 2001, developer: "Camelot", genre: "Role-playing", blurb: "Magic you use on the world, and not only on monsters. The battles still look too good for the machine they’re on.", also: ["Golden_Sun_A", "Golden Sun - The Broken Seal"], hue: 0.12, note: "The story carries straight on in The Lost Age."),
        .init(rank: 6, title: "Metroid: Zero Mission", year: 2004, developer: "Nintendo", genre: "Exploration", blurb: "The first one again, as you remember it and not as it was; and just when you think it’s over, it takes your suit away.", also: ["Metroid - Zero Mission", "ZEROMISSIONE", "ZEROMISSIONP"], hue: 0.07),
        .init(rank: 7, title: "Mario & Luigi: Superstar Saga", year: 2003, developer: "AlphaDream", genre: "Role-playing", blurb: "A button for each brother, and jokes that land. The villain’s grammar is a joy.", also: ["Mario & Luigi - Superstar Saga", "MARIO&LUIGIU", "MARIO&LUIGIP"], hue: 0.38),
        .init(rank: 8, title: "Final Fantasy Tactics Advance", year: 2003, developer: "Square", genre: "Strategy", blurb: "A snowball fight, an old book, and a town turned into somewhere better. Not everyone wants to go home.", also: ["FFTA_USVER.", "FFTA_EUVER."], hue: 0.60),
        .init(rank: 9, title: "WarioWare, Inc.", year: 2003, developer: "Nintendo", genre: "Party", blurb: "Two hundred games, five seconds each. Pick a nose, catch the toast, don’t blink.", also: ["WarioWare, Inc. - Mega Microgame$!", "WarioWare, Inc.: Minigame Mania", "WarioWare, Inc. - Minigame Mania", "WARIOWAREINC", "Wario Ware, Inc."], hue: 0.15),
        .init(rank: 10, title: "Fire Emblem", year: 2003, developer: "Intelligent Systems", genre: "Strategy", blurb: "Look after them: when they’re gone, they’re gone. The first to leave Japan, and a fine place to start.", also: ["Fire Emblem - Rekka no Ken", "Fire Emblem: The Blazing Blade", "FIREEMBLEME"], hue: 0.99),
        .init(rank: 11, title: "Mother 3", year: 2006, developer: "HAL Laboratory and Brownie Brown", genre: "Role-playing", blurb: "A family, a village, and what happens when somebody sells it happiness. Bring a handkerchief.", also: ["MOTHER3"], hue: 0.10, note: "It was only ever sold in Japan."),
        .init(rank: 12, title: "Pokémon Emerald", year: 2004, developer: "Game Freak", genre: "Role-playing", blurb: "Ruby and Sapphire, with both sets of villains and a great deal more to do at the end. The berries grow by the clock in the cartridge.", also: ["Pokemon - Emerald Version", "Pokemon Emerald", "POKEMON EMER"], hue: 0.42, note: "Trading needs a second console and a cable, which MacGba hasn’t got."),
        .init(rank: 13, title: "Super Mario Advance 4", year: 2003, developer: "Nintendo", genre: "Platform", blurb: "Super Mario Bros. 3, tidied up and with the sound redone. It may be the best thing you can put in your pocket.", also: ["Super Mario Advance 4 - Super Mario Bros. 3", "Super Mario Advance 4: Super Mario Bros. 3", "SUPER MARIOD"], hue: 0.04),
        .init(rank: 14, title: "Rhythm Tengoku", year: 2006, developer: "Nintendo", genre: "Music", blurb: "Samurai, a chorus, a marching band, and one button. Shut your eyes if it helps.", also: ["RHYTHMTENGOK"], hue: 0.90, note: "Only sold in Japan. You need very little Japanese, and a good ear."),
        .init(rank: 15, title: "Astro Boy: Omega Factor", year: 2003, developer: "Treasure and Hitmaker", genre: "Action", blurb: "Treasure, at full tilt. Get to the end and it’s only half of it.", also: ["Astro Boy - Omega Factor", "ASTROBOY"], hue: 0.57),
        .init(rank: 16, title: "Mega Man Zero 3", year: 2004, developer: "Inti Creates", genre: "Action", blurb: "Quick, sharp and merciless, and worth it. The third’s where it all comes together.", also: ["MEGAMANZERO3", "Rockman Zero 3"], hue: 0.97),
        .init(rank: 17, title: "Kirby & the Amazing Mirror", year: 2004, developer: "HAL Laboratory", genre: "Platform", blurb: "Four Kirbys, one enormous maze, and a telephone to call the others with.", also: ["Kirby & The Amazing Mirror", "AGB KIRBY AM"], hue: 0.93),
        .init(rank: 18, title: "Drill Dozer", year: 2005, developer: "Game Freak", genre: "Platform", blurb: "L goes one way, R goes the other, and everything in between gets drilled.", also: ["DRILL DOZER"], hue: 0.88, note: "The cartridge shook. This one doesn’t."),
        .init(rank: 19, title: "Gunstar Super Heroes", year: 2005, developer: "Treasure", genre: "Run and gun", blurb: "Forty minutes long, and not a dull one among them. Nothing else pushes the console like it.", also: ["Gunstar Future Heroes", "GUNSTARSUPER", "Gunstar Heroes"], hue: 0.05),
        .init(rank: 20, title: "Wario Land 4", year: 2001, developer: "Nintendo", genre: "Platform", blurb: "Run in, take everything, and run out before the clock stops. The music has gone quite mad.", also: ["WARIOLAND4", "WARIOLANDE"], hue: 0.14),
        .init(rank: 21, title: "F-Zero: Maximum Velocity", year: 2001, developer: "NDcube", genre: "Racing", blurb: "There at the launch, going very fast indeed, and in no mood to help.", also: ["F-Zero - Maximum Velocity", "F-ZERO ADVAN", "F-Zero for Game Boy Advance"], hue: 0.66),
        .init(rank: 22, title: "Mario Kart: Super Circuit", year: 2001, developer: "Intelligent Systems", genre: "Racing", blurb: "Every track’s flat, and none of them feels it. Collect the coins, and the old ones come out to play.", also: ["Mario Kart - Super Circuit", "MARIOKART"], hue: 0.01),
        .init(rank: 23, title: "Sonic Advance 2", year: 2002, developer: "Dimps and Sonic Team", genre: "Platform", blurb: "He’d never been this quick before. Blink, and you’re in the next zone.", also: ["SONICADVANC2"], hue: 0.62),
        .init(rank: 24, title: "Harvest Moon: Friends of Mineral Town", year: 2003, developer: "Marvelous", genre: "Farming", blurb: "Turnips in spring, tomatoes in summer, and a horse. Quite a few of us never left.", also: ["Harvest Moon - Friends of Mineral Town", "HARVESTMOGBA"], hue: 0.27),
        .init(rank: 25, title: "Boktai: The Sun Is in Your Hand", year: 2003, developer: "Konami", genre: "Action", blurb: "A vampire hunter whose gun runs on daylight. The cartridge has a sensor, and expects you to go outdoors.", also: ["Boktai - The Sun Is in Your Hand", "BOKTAI"], hue: 0.17, note: "MacGba hasn’t a sun yet, so it’s always night here."),
    ]
}

/// A program that comes with MacGba.
struct Included: Identifiable {
    let file: String, title: String, detail: String, about: String, hue: Double
    var id: String { file }
    var url: URL? { AppSettings.resource("programs/\(file)") }
    static let all: [Included] = [
        .init(file: "Hello.s", title: "Hello", detail: "Demo · Thumb", about: "Four layers and glass clouds, a sky and some water done with DMA, sixteen marbles, and a tune on all the sound there is.", hue: 0.57),
        .init(file: "Glide.s", title: "Glide", detail: "Demo · ARM and Thumb", about: "An island, laid flat and flown over: a new sum for every line. The D-pad steers, A goes faster and B slower.", hue: 0.36),
        .init(file: "Burrow.s", title: "Burrow", detail: "Game · Thumb", about: "A long hungry mole and a garden full of berries. START to play, and the D-pad to turn. The best score’s kept in the cartridge.", hue: 0.08),
    ]
}
