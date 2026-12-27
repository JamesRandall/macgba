//! What the hardware's registers and the BIOS's calls are called, as the
//! programmers' manuals have them.

pub const REGISTERS: [(u16, &str); 120] = [
    (0x000, "DISPCNT"), (0x002, "GREENSWAP"), (0x004, "DISPSTAT"), (0x006, "VCOUNT"), (0x008, "BG0CNT"), (0x00A, "BG1CNT"), (0x00C, "BG2CNT"), (0x00E, "BG3CNT"), (0x010, "BG0HOFS"), (0x012, "BG0VOFS"), (0x014, "BG1HOFS"), (0x016, "BG1VOFS"), (0x018, "BG2HOFS"), (0x01A, "BG2VOFS"), (0x01C, "BG3HOFS"), (0x01E, "BG3VOFS"),
    (0x020, "BG2PA"), (0x022, "BG2PB"), (0x024, "BG2PC"), (0x026, "BG2PD"), (0x028, "BG2X"), (0x02A, "BG2X_H"), (0x02C, "BG2Y"), (0x02E, "BG2Y_H"), (0x030, "BG3PA"), (0x032, "BG3PB"), (0x034, "BG3PC"), (0x036, "BG3PD"), (0x038, "BG3X"), (0x03A, "BG3X_H"), (0x03C, "BG3Y"), (0x03E, "BG3Y_H"),
    (0x040, "WIN0H"), (0x042, "WIN1H"), (0x044, "WIN0V"), (0x046, "WIN1V"), (0x048, "WININ"), (0x04A, "WINOUT"), (0x04C, "MOSAIC"), (0x050, "BLDCNT"), (0x052, "BLDALPHA"), (0x054, "BLDY"),
    (0x060, "SOUND1CNT_L"), (0x062, "SOUND1CNT_H"), (0x064, "SOUND1CNT_X"), (0x068, "SOUND2CNT_L"), (0x06C, "SOUND2CNT_H"), (0x070, "SOUND3CNT_L"), (0x072, "SOUND3CNT_H"), (0x074, "SOUND3CNT_X"), (0x078, "SOUND4CNT_L"), (0x07C, "SOUND4CNT_H"), (0x080, "SOUNDCNT_L"), (0x082, "SOUNDCNT_H"), (0x084, "SOUNDCNT_X"), (0x088, "SOUNDBIAS"),
    (0x090, "WAVE_RAM0"), (0x092, "WAVE_RAM0_H"), (0x094, "WAVE_RAM1"), (0x096, "WAVE_RAM1_H"), (0x098, "WAVE_RAM2"), (0x09A, "WAVE_RAM2_H"), (0x09C, "WAVE_RAM3"), (0x09E, "WAVE_RAM3_H"), (0x0A0, "FIFO_A"), (0x0A2, "FIFO_A_H"), (0x0A4, "FIFO_B"), (0x0A6, "FIFO_B_H"),
    (0x0B0, "DMA0SAD"), (0x0B2, "DMA0SAD_H"), (0x0B4, "DMA0DAD"), (0x0B6, "DMA0DAD_H"), (0x0B8, "DMA0CNT_L"), (0x0BA, "DMA0CNT_H"), (0x0BC, "DMA1SAD"), (0x0BE, "DMA1SAD_H"), (0x0C0, "DMA1DAD"), (0x0C2, "DMA1DAD_H"), (0x0C4, "DMA1CNT_L"), (0x0C6, "DMA1CNT_H"),
    (0x0C8, "DMA2SAD"), (0x0CA, "DMA2SAD_H"), (0x0CC, "DMA2DAD"), (0x0CE, "DMA2DAD_H"), (0x0D0, "DMA2CNT_L"), (0x0D2, "DMA2CNT_H"), (0x0D4, "DMA3SAD"), (0x0D6, "DMA3SAD_H"), (0x0D8, "DMA3DAD"), (0x0DA, "DMA3DAD_H"), (0x0DC, "DMA3CNT_L"), (0x0DE, "DMA3CNT_H"),
    (0x100, "TM0CNT_L"), (0x102, "TM0CNT_H"), (0x104, "TM1CNT_L"), (0x106, "TM1CNT_H"), (0x108, "TM2CNT_L"), (0x10A, "TM2CNT_H"), (0x10C, "TM3CNT_L"), (0x10E, "TM3CNT_H"), (0x120, "SIOMULTI0"), (0x122, "SIOMULTI1"), (0x124, "SIOMULTI2"), (0x126, "SIOMULTI3"), (0x128, "SIOCNT"), (0x12A, "SIOMLT_SEND"), (0x130, "KEYINPUT"), (0x132, "KEYCNT"),
    (0x134, "RCNT"), (0x140, "JOYCNT"), (0x150, "JOY_RECV"), (0x152, "JOY_RECV_H"), (0x154, "JOY_TRANS"), (0x156, "JOY_TRANS_H"), (0x158, "JOYSTAT"), (0x200, "IE"), (0x202, "IF"), (0x204, "WAITCNT"), (0x208, "IME"), (0x300, "POSTFLG"),
];
/// Pairs that are one register, and others' names for some.
const MORE: [(&str, u16); 12] = [
    ("SIODATA32", 0x120), ("SIODATA8", 0x12A), ("HALTCNT", 0x301), ("DMA0CNT", 0xB8), ("DMA1CNT", 0xC4), ("DMA2CNT", 0xD0), ("DMA3CNT", 0xDC), ("TM0CNT", 0x100), ("TM1CNT", 0x104), ("TM2CNT", 0x108), ("TM3CNT", 0x10C), ("WAVE_RAM", 0x90),
];

/// A register's name, for an address it's at.
pub fn hardware(a: u32) -> Option<String> {
    if a >> 16 != 0x400 {
        return None;
    }
    REGISTERS.binary_search_by_key(&(a as u16), |r| r.0).ok().map(|i| REGISTERS[i].1.into())
}
/// Where a register is: with or without the REG_ that C has in front of it.
pub fn address(n: &str) -> Option<u32> {
    let n = n.strip_prefix("REG_").or(n.strip_prefix("reg_")).unwrap_or(n);
    all().find(|r| r.0.eq_ignore_ascii_case(n)).map(|r| r.1)
}
pub fn all() -> impl Iterator<Item = (String, u32)> {
    REGISTERS.iter().map(|r| (r.1, r.0)).chain(MORE).map(|(n, a)| (n.to_string(), 0x0400_0000 | a as u32))
}

/// The BIOS's calls, by number.
pub const CALLS: [&str; 43] = [
    "SoftReset", "RegisterRamReset", "Halt", "Stop", "IntrWait", "VBlankIntrWait", "Div", "DivArm", "Sqrt", "ArcTan", "ArcTan2", "CpuSet", "CpuFastSet", "GetBiosChecksum", "BgAffineSet", "ObjAffineSet", "BitUnPack", "LZ77UnCompWram", "LZ77UnCompVram", "HuffUnComp", "RLUnCompWram", "RLUnCompVram",
    "Diff8bitUnFilterWram", "Diff8bitUnFilterVram", "Diff16bitUnFilter", "SoundBias", "SoundDriverInit", "SoundDriverMode", "SoundDriverMain", "SoundDriverVSync", "SoundChannelClear", "MidiKey2Freq", "MusicPlayerOpen", "MusicPlayerStart", "MusicPlayerStop", "MusicPlayerContinue", "MusicPlayerFadeOut", "MultiBoot", "HardReset", "CustomHalt", "SoundDriverVSyncOff", "SoundDriverVSyncOn", "SoundGetJumpList",
];
pub fn call(n: u32) -> Option<&'static str> {
    CALLS.get(n as usize).copied()
}
