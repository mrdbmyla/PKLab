use arm_decoder::{
    arm::{self, UncondInstr},
    thumb, Processor,
};

const V5: [bool; 2] = [false, true];
const TOUS: [bool; 2] = [true, true];
const PROCESSEURS: [Processor; 2] = [Processor::Arm7Tdmi, Processor::Arm9Es];

type Motif = (&'static str, &'static str, [bool; 2]);

const ARM: &[Motif] = &[
    ("Mul acc=A set_flags=S", "000000AS 1001", TOUS),
    ("MulLong acc=A set_flags=S signed=U", "00001UAS 1001", TOUS),
    ("Swp byte=B", "00010B00 1001", TOUS),
    ("Strh P=P W=W up=U imm=I", "000PUIW0 1011", TOUS),
    ("Ldrh P=P W=W up=U imm=I", "000PUIW1 1011", TOUS),
    ("Ldrd P=P W=W up=U imm=I", "000PUIW0 1101", TOUS),
    ("Strd P=P W=W up=U imm=I", "000PUIW0 1111", TOUS),
    ("Ldrsb P=P W=W up=U imm=I", "000PUIW1 1101", TOUS),
    ("Ldrsh P=P W=W up=U imm=I", "000PUIW1 1111", TOUS),
    ("Mrs spsr=R", "00010R00 0000", TOUS),
    ("Msr reg spsr=R", "00010R10 0000", TOUS),
    ("Msr imm spsr=R", "00110R10 xxxx", TOUS),
    ("Bx link=0", "00010010 0001", TOUS),
    ("Bx link=1", "00010010 0011", V5),
    ("Clz", "00010110 0001", V5),
    ("Sat sub=S doubled=D", "00010DS0 0101", V5),
    ("Bkpt", "00010010 0111", V5),
    ("Smulxy acc=1", "00010000 1xx0", TOUS),
    ("Smulwy acc=1", "00010010 1x00", TOUS),
    ("Smulwy acc=0", "00010010 1x10", TOUS),
    ("Smlalxy", "00010100 1xx0", TOUS),
    ("Smulxy acc=0", "00010110 1xx0", TOUS),
    ("Dp op=OPQR flags=S reg shift=TV byimm=1", "000OPQRS xTV0", TOUS),
    ("Dp op=OPQR flags=S reg shift=TV byimm=0", "000OPQRS 0TV1", TOUS),
    ("Dp op=OPQR flags=S imm", "001OPQRS xxxx", TOUS),
    ("Ldst load=L byte=B P=P W=W up=U imm", "010PUBWL xxxx", TOUS),
    ("Ldst load=L byte=B P=P W=W up=U reg shift=TV", "011PUBWL xTV0", TOUS),
    ("Ldm load=L up=U before=P wb=W s=S", "100PUSWL xxxx", TOUS),
    ("Branch link=L", "101Lxxxx xxxx", TOUS),
    ("Mcrr", "11000100 xxxx", V5),
    ("Mrrc", "11000101 xxxx", V5),
    ("Stc", "1101xxx0 xxxx", TOUS),
    ("Stc", "11001xx0 xxxx", TOUS),
    ("Stc", "11000x10 xxxx", TOUS),
    ("Ldc", "1101xxx1 xxxx", TOUS),
    ("Ldc", "11001xx1 xxxx", TOUS),
    ("Ldc", "11000x11 xxxx", TOUS),
    ("Cdp", "1110xxxx xxx0", TOUS),
    ("Mcr", "1110xxx0 xxx1", TOUS),
    ("Mrc", "1110xxx1 xxx1", TOUS),
    ("Swi", "1111xxxx xxxx", TOUS),
];

const ARM_1111: &[Motif] = &[
    ("Pld", "0101x101 xxxx", V5),
    ("Pld", "0111x101 xxx0", V5),
    ("BlxImm", "101xxxxx xxxx", V5),
    ("Stc", "1101xxx0 xxxx", V5),
    ("Stc", "11001xx0 xxxx", V5),
    ("Stc", "11000x10 xxxx", V5),
    ("Ldc", "1101xxx1 xxxx", V5),
    ("Ldc", "11001xx1 xxxx", V5),
    ("Ldc", "11000x11 xxxx", V5),
    ("Cdp", "1110xxxx xxx0", V5),
    ("Mcr", "1110xxx0 xxx1", V5),
    ("Mrc", "1110xxx1 xxx1", V5),
];

const THUMB: &[Motif] = &[
    ("Shift ty=0 n=ABCDE", "00000ABCDE", TOUS),
    ("Shift ty=1 n=ABCDE", "00001ABCDE", TOUS),
    ("Shift ty=2 n=ABCDE", "00010ABCDE", TOUS),
    ("AddSub sub=S imm=I op=ABC", "00011ISABC", TOUS),
    ("Imm8 ty=OP reg=ABC", "001OPABCxx", TOUS),
    ("Alu OPQR", "010000OPQR", TOUS),
    ("Special ty=0 h1=H h2=J", "01000100HJ", TOUS),
    ("Special ty=1 h1=H h2=J", "01000101HJ", TOUS),
    ("Special ty=2 h1=H h2=J", "01000110HJ", TOUS),
    ("Bx link=0 high=H", "010001110H", TOUS),
    ("Bx link=1 high=H", "010001111H", V5),
    ("LdrPc reg=ABC", "01001ABCxx", TOUS),
    ("LdstReg ty=OPQ off=ABC", "0101OPQABC", TOUS),
    ("LdstImm byte=Z load=L off=ABCDE", "011ZLABCDE", TOUS),
    ("LdstHalf load=L off=ABCDE", "1000LABCDE", TOUS),
    ("LdstSp load=L reg=ABC", "1001LABCxx", TOUS),
    ("AddSpPc sp=S reg=ABC", "1010SABCxx", TOUS),
    ("AddSp sub=S", "10110000Sx", TOUS),
    ("PushPop pop=L r=R", "1011L10Rxx", TOUS),
    ("Bkpt", "10111110xx", V5),
    ("LdmStm load=L reg=ABC", "1100LABCxx", TOUS),
    ("Swi", "11011111xx", TOUS),
    ("B", "11100xxxxx", TOUS),
    ("BlSuffix x=1", "11101xxxxx", V5),
    ("BlPrefix", "11110xxxxx", TOUS),
    ("BlSuffix x=0", "11111xxxxx", TOUS),
];

fn filtre((nom, motif, versions): &Motif, cle: usize, v5: usize) -> Option<String> {
    if !versions[v5] {
        return None;
    }
    let motif: Vec<char> = motif.chars().filter(|c| *c != ' ').collect();
    let mut valeurs = std::collections::HashMap::new();
    for (i, c) in motif.iter().enumerate() {
        let bit = cle >> (motif.len() - 1 - i) & 1;
        match c {
            '0' if bit == 1 => return None,
            '1' if bit == 0 => return None,
            '0' | '1' | 'x' => {}
            c => {
                valeurs.insert(*c, bit);
            }
        }
    }
    let (tete, reste) = nom.split_once(' ').unwrap_or((nom, ""));
    let mut sortie = tete.to_string();
    for mot in reste.split_whitespace() {
        let (cle, lettres) = mot.split_once('=').unwrap_or(("", mot));
        let lettres_seules = !lettres.is_empty() && lettres.chars().all(|c| valeurs.contains_key(&c));
        sortie += " ";
        if lettres_seules {
            let n = lettres.chars().fold(0, |n, c| n << 1 | valeurs[&c]);
            sortie += &format!("{cle}={n}");
        } else {
            sortie += mot;
        }
    }
    Some(sortie)
}

fn unique(motifs: &[Motif], cle: usize, v5: usize) -> String {
    let trouves: Vec<_> = motifs.iter().filter_map(|m| filtre(m, cle, v5)).collect();
    assert!(trouves.len() <= 1, "cle {cle:#05X} ambigue: {trouves:?}");
    trouves.into_iter().next().unwrap_or("Undefined".into())
}

fn b(v: bool) -> u8 {
    u8::from(v)
}

fn texte_arm(i: arm::Instr) -> String {
    use arm::{DpOperand, DspMulTy, Instr, MiscAddressing, MsrTy, WbAddressing, WbOff};
    match i {
        Instr::Mrs { spsr } => format!("Mrs spsr={}", b(spsr)),
        Instr::Msr { ty: MsrTy::Reg, spsr } => format!("Msr reg spsr={}", b(spsr)),
        Instr::Msr { ty: MsrTy::Imm, spsr } => format!("Msr imm spsr={}", b(spsr)),
        Instr::Bx { link } => format!("Bx link={}", b(link)),
        Instr::Clz => "Clz".into(),
        Instr::SatAddSub { sub, doubled } => format!("Sat sub={} doubled={}", b(sub), b(doubled)),
        Instr::Bkpt => "Bkpt".into(),
        Instr::DspMul(DspMulTy::Smulxy { acc }) => format!("Smulxy acc={}", b(acc)),
        Instr::DspMul(DspMulTy::Smulwy { acc }) => format!("Smulwy acc={}", b(acc)),
        Instr::DspMul(DspMulTy::Smlalxy) => "Smlalxy".into(),
        Instr::DpOp { ty, set_flags, op } => {
            let debut = format!("Dp op={} flags={}", ty as u8, b(set_flags));
            match op {
                DpOperand::Imm => format!("{debut} imm"),
                DpOperand::Reg { shift_ty, shift_imm } => {
                    format!("{debut} reg shift={} byimm={}", shift_ty as u8, b(shift_imm))
                }
            }
        }
        Instr::Mul { acc, set_flags } => format!("Mul acc={} set_flags={}", b(acc), b(set_flags)),
        Instr::MulLong { acc, set_flags, signed } => {
            format!("MulLong acc={} set_flags={} signed={}", b(acc), b(set_flags), b(signed))
        }
        Instr::Swp { byte } => format!("Swp byte={}", b(byte)),
        Instr::MiscTransfer { ty, addressing, offset_upwards, offset_imm } => {
            let adressage = match addressing {
                MiscAddressing::Post => "post",
                MiscAddressing::PreNoWb => "pre",
                MiscAddressing::Pre => "pre!",
            };
            format!("{ty:?} {adressage} up={} imm={}", b(offset_upwards), b(offset_imm))
        }
        Instr::WbTransfer { load, byte, addressing, offset_upwards, offset } => {
            let adressage = match addressing {
                WbAddressing::Post => "post",
                WbAddressing::PostUser => "post-user",
                WbAddressing::PreNoWb => "pre",
                WbAddressing::Pre => "pre!",
            };
            let decalage = match offset {
                WbOff::Imm => "imm".to_string(),
                WbOff::Reg(ty) => format!("reg shift={}", ty as u8),
            };
            format!("Ldst load={} byte={} {adressage} up={} {decalage}", b(load), b(byte), b(offset_upwards))
        }
        Instr::TransferMultiple { load, increment, base_excluded, writeback, s_bit } => format!(
            "Ldm load={} up={} before={} wb={} s={}",
            b(load), b(increment), b(base_excluded), b(writeback), b(s_bit)
        ),
        Instr::Branch { link } => format!("Branch link={}", b(link)),
        autre => format!("{autre:?}"),
    }
}

fn adressage(texte: String) -> String {
    let user = if texte.starts_with("Ldst") { "post-user" } else { "post" };
    texte
        .replace("P=0 W=0", "post")
        .replace("P=0 W=1", user)
        .replace("P=1 W=0", "pre")
        .replace("P=1 W=1", "pre!")
}

#[test]
fn arm_conditionnel_sur_les_4096_cles() {
    for (v5, processeur) in PROCESSEURS.into_iter().enumerate() {
        let table = arm::cond(processeur);
        assert_eq!(table.len(), 0x1000);
        for (cle, instr) in table.into_iter().enumerate() {
            let comparaison_sans_drapeaux = cle >> 4 & 0xD9 == 0x10;
            let extension = cle >> 9 == 0 && cle & 9 == 9;
            let motifs: Vec<Motif> = ARM
                .iter()
                .filter(|m| !(m.0.starts_with("Dp") && (comparaison_sans_drapeaux || extension)))
                .copied()
                .collect();
            let attendu = adressage(unique(&motifs, cle, v5));
            assert_eq!(texte_arm(instr), attendu, "{processeur:?} cle {cle:#05X}");
        }
    }
}

#[test]
fn arm_inconditionnel_sur_les_4096_cles() {
    for (v5, processeur) in PROCESSEURS.into_iter().enumerate() {
        let table = arm::uncond(processeur);
        assert_eq!(table.len(), 0x1000);
        for (cle, instr) in table.into_iter().enumerate() {
            assert_eq!(format!("{instr:?}"), unique(ARM_1111, cle, v5), "{processeur:?} {cle:#05X}");
        }
    }
}

fn texte_thumb(i: thumb::Instr) -> String {
    use thumb::Instr;
    match i {
        Instr::ShiftImm { ty, shift } => format!("Shift ty={} n={shift}", ty as u8),
        Instr::AddSubRegImm3 { sub, imm3, op } => format!("AddSub sub={} imm={} op={op}", b(sub), b(imm3)),
        Instr::DpOpImm8 { ty, reg } => format!("Imm8 ty={} reg={reg}", ty as u8),
        Instr::DpOpReg(ty) => format!("Alu ={}", ty as u8),
        Instr::DpOpSpecial { ty, h1, h2 } => format!("Special ty={} h1={} h2={}", ty as u8, b(h1), b(h2)),
        Instr::Bx { link, addr_high_reg } => format!("Bx link={} high={}", b(link), b(addr_high_reg)),
        Instr::LoadPcRel { reg } => format!("LdrPc reg={reg}"),
        Instr::LoadStoreReg { ty, offset_reg } => format!("LdstReg ty={} off={offset_reg}", ty as u8),
        Instr::LoadStoreWbImm { byte, load, offset } => {
            format!("LdstImm byte={} load={} off={offset}", b(byte), b(load))
        }
        Instr::LoadStoreHalfImm { load, offset } => format!("LdstHalf load={} off={offset}", b(load)),
        Instr::LoadStoreStack { load, reg } => format!("LdstSp load={} reg={reg}", b(load)),
        Instr::AddSpPcImm { sp, dst_reg } => format!("AddSpPc sp={} reg={dst_reg}", b(sp)),
        Instr::AddSubSpImm7 { sub } => format!("AddSp sub={}", b(sub)),
        Instr::PushPop { pop, push_r14_pop_r15 } => format!("PushPop pop={} r={}", b(pop), b(push_r14_pop_r15)),
        Instr::LoadStoreMultiple { load, base_reg } => format!("LdmStm load={} reg={base_reg}", b(load)),
        Instr::CondBranch { cond } => format!("Bcond {cond}"),
        Instr::Branch => "B".into(),
        Instr::BlSuffix { exchange } => format!("BlSuffix x={}", b(exchange)),
        autre => format!("{autre:?}"),
    }
}

#[test]
fn thumb_sur_les_1024_cles() {
    for (v5, processeur) in PROCESSEURS.into_iter().enumerate() {
        let table = thumb::thumb(processeur);
        assert_eq!(table.len(), 0x400);
        for (cle, instr) in table.into_iter().enumerate() {
            let cond = cle >> 2 & 0xF;
            let attendu = if cle >> 6 == 0xD && cond < 14 {
                format!("Bcond {cond}")
            } else {
                unique(THUMB, cle, v5)
            };
            assert_eq!(texte_thumb(instr), attendu, "{processeur:?} cle {cle:#05X}");
        }
    }
}

#[test]
fn ordre_des_noms_attendu_par_dust() {
    use arm::DpOpTy;
    use thumb::{DpOpRegTy, LoadStoreTy};
    assert_eq!([DpOpTy::And as u8, DpOpTy::Tst as u8, DpOpTy::Mov as u8, DpOpTy::Mvn as u8], [0, 8, 13, 15]);
    assert_eq!([DpOpRegTy::Ror as u8, DpOpRegTy::Neg as u8, DpOpRegTy::Mul as u8], [7, 9, 13]);
    assert_eq!([LoadStoreTy::Strh as u8, LoadStoreTy::Ldrsb as u8, LoadStoreTy::Ldrsh as u8], [1, 3, 7]);
}

#[test]
fn appels_internes_de_dust_restent_indefinis() {
    for p in PROCESSEURS {
        assert_eq!(arm::cond(p)[0x601], arm::Instr::Undefined);
        assert_eq!(arm::cond(p)[0x605], arm::Instr::Undefined);
        assert_eq!(arm::uncond(p)[0xF05], UncondInstr::Undefined);
    }
}
