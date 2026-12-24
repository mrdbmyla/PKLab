
use emu_utils::{
    def_event_slot_index, def_event_slots, def_timestamp, load_slice_in_place, make_zero,
    mem_prelude::*, schedule::Schedule, store_slice, zero, zeroed_box, Fifo, LoadableInPlace,
    PersistentReadSavestate, PersistentWriteSavestate, ReadError, ReadSavestate, Savestate,
    Storable, WriteSavestate,
};
use emu_utils::simd::i32x4;
use std::{cell::Cell, collections::VecDeque, panic::catch_unwind};

struct Alea(u64);

impl Alea {
    fn suivant(&mut self, borne: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % borne
    }
}

fn ecrit<T: Storable>(v: &mut T) -> Vec<u8> {
    let mut o = vec![];
    PersistentWriteSavestate::new(&mut o).store(v).unwrap();
    o
}

fn lit<T: LoadableInPlace>(d: &[u8], v: &mut T) -> Result<(), ReadError> {
    PersistentReadSavestate::new(d).unwrap().load_into(v)
}

mod bornes {
    use emu_utils::{bounded_int_from_into, bounded_int_lit, bounded_int_savestate};
    bounded_int_lit!(pub struct Simple(u8), max 9);
    bounded_int_savestate!(Simple(u8));
    bounded_int_lit!(pub struct Masque(u16), max 0x1C, mask 0x1C);
    bounded_int_lit!(pub struct Minimum(u32), min 0x3F, max 0x7F);
    bounded_int_from_into!(Minimum(u32));
}
use bornes::{Masque, Minimum, Simple};

#[test]
fn entiers_bornes() {
    for v in 0..=u8::MAX {
        assert_eq!(Simple::new_checked(v).map(Simple::get), (v <= 9).then_some(v));
    }
    for v in 0..=0x100 {
        assert_eq!(Masque::new_checked(v).is_some(), v <= 0x1C && v % 4 == 0, "{v}");
        let v = u32::from(v);
        assert_eq!(Minimum::new_checked(v).is_some(), (0x3F..=0x7F).contains(&v));
    }
    assert_eq!(u32::from(Minimum::from(0x40)), 0x40);
    assert!(catch_unwind(|| Simple::new(10)).is_err());
    assert!(catch_unwind(|| Masque::new(3)).is_err());
}

#[test]
fn file_comme_un_modele() {
    let mut f = Fifo::<u32, 5>::new();
    let mut m = VecDeque::new();
    let mut a = Alea(0x1234_5678_9ABC);
    for n in 0..100_000_u32 {
        match a.suivant(20) {
            0..=9 => {
                assert_eq!(f.write(n).is_some(), m.len() < 5);
                if m.len() < 5 {
                    m.push_back(n);
                }
            }
            10..=18 => assert_eq!(f.read(), m.pop_front()),
            _ => {
                let mut g = Fifo::new();
                lit(&ecrit(&mut f), &mut g).unwrap();
                assert_eq!(g.len(), f.len());
                f = g;
                if a.suivant(10) == 0 {
                    f.clear();
                    m.clear();
                }
            }
        }
        assert_eq!((f.len(), f.is_empty(), f.is_full()), (m.len(), m.is_empty(), m.len() == 5));
        assert_eq!(f.peek(), m.front().copied());
    }
}

#[test]
fn file_trop_longue_refusee() {
    let mut grande = Fifo::<u8, 8>::new();
    for i in 0..8 {
        grande.write(i).unwrap();
    }
    assert_eq!(lit(&ecrit(&mut grande), &mut Fifo::<u8, 4>::new()), Err(ReadError::InvalidValue));
}

def_timestamp!(#[derive(Savestate)] pub struct Temps);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Savestate)]
enum Evenement {
    #[default]
    Rien,
    Numero(u32),
}

def_event_slots! {
    mod cases,
    Case,
    UN,
    #[cfg(any())]
    ABSENT,
    PLAGE_DEBUT..PLAGE_FIN 4,
    DERNIER,
}
def_event_slot_index!(borne_case, cases, struct Case(u8));

#[test]
fn numeros_des_cases() {
    assert_eq!(cases::LEN, 6);
    assert_eq!([cases::UN, cases::PLAGE_DEBUT, cases::PLAGE_FIN, cases::DERNIER].map(Case::get), [0, 1, 4, 5]);
}

#[test]
fn ordonnanceur_comme_un_modele() {
    let mut s = Schedule::<Temps, Evenement, Case, { cases::LEN }>::new();
    let mut m: [(Option<u64>, Evenement); 6] = [(None, Evenement::Rien); 6];
    let mut a = Alea(42);
    let mut maintenant = 0;
    for n in 0..200_000_u32 {
        let i = a.suivant(6) as usize;
        let c = Case::new(i as u8);
        match a.suivant(8) {
            0..=2 => {
                let t = maintenant + a.suivant(12);
                s.set_event(c, Evenement::Numero(n));
                s.schedule(c, Temps(t));
                m[i] = (Some(t), Evenement::Numero(n));
            }
            3 => {
                s.cancel(c);
                m[i].0 = None;
            }
            4 if n % 50 == 0 => {
                let mut r = Schedule::new();
                lit(&ecrit(&mut s), &mut r).unwrap();
                s = r;
            }
            _ => {
                maintenant += a.suivant(4);
                loop {
                    let prochain = (0..6).filter_map(|i| m[i].0.map(|t| (t, i))).min();
                    let attendu = prochain.filter(|p| p.0 <= maintenant);
                    let obtenu = s.pop_pending_event(Temps(maintenant));
                    assert_eq!(obtenu, attendu.map(|(t, i)| (m[i].1, Temps(t))));
                    match attendu {
                        Some((_, i)) => m[i].0 = None,
                        None => break,
                    }
                }
            }
        }
        assert_eq!(s.is_scheduled(c), m[i].0.is_some());
        let prochain = m.iter().filter_map(|e| e.0).min().unwrap_or(u64::MAX);
        assert_eq!(s.next_event_time(), Temps(prochain));
    }
}

fn verifie_largeur<T: MemValue + PartialEq + std::fmt::Debug>(motif: &[u8], le: impl Fn(&[u8]) -> T, be: impl Fn(&[u8]) -> T) {
    let n = size_of::<T>();
    let cellule = OwnedBytesCellPtr::<64>::new_zeroed();
    unsafe { cellule.as_mut_arr() }.copy_from_slice(motif);
    for a in 0..=64 - n {
        let (l, b) = (le(&motif[a..a + n]), be(&motif[a..a + n]));
        assert_eq!(motif.read_le::<T>(a), l);
        assert_eq!(motif.read_be::<T>(a), b);
        assert_eq!(cellule.read_le::<T>(a), l);
        assert_eq!(unsafe { cellule.read_le_unchecked::<T>(a) }, l);
        for i in 0..n {
            assert_eq!(l.le_byte(i), motif[a + i]);
        }
        let mut o = [0xEE_u8; 64];
        o.write_le(a, l);
        assert_eq!(&o[a..a + n], &motif[a..a + n]);
        o.fill(0xEE);
        o.write_be(a, b);
        assert_eq!(&o[a..a + n], &motif[a..a + n]);
        assert!(o[..a].iter().chain(&o[a + n..]).all(|v| *v == 0xEE));
        let autre = OwnedBytesCellPtr::<64>::new_zeroed();
        autre.write_le(a, l);
        assert_eq!(unsafe { &autre.as_arr()[a..a + n] }, &motif[a..a + n]);
        if a % n == 0 {
            unsafe {
                assert_eq!(cellule.read_le_aligned_unchecked::<T>(a), l);
                assert_eq!(T::read_le_aligned(cellule.as_ptr().add(a).cast()), l);
                autre.write_le_aligned_unchecked(a, zero::<T>());
                assert_eq!(autre.read_le::<T>(a), zero());
                l.write_le_aligned(autre.as_mut_ptr().add(a).cast());
                assert_eq!(autre.read_le::<T>(a), l);
            }
        }
    }
    for a in [65 - n, 64, usize::MAX - 1, usize::MAX] {
        assert!(catch_unwind(|| motif.read_le::<T>(a)).is_err());
        assert!(catch_unwind(|| [0_u8; 64].write_le::<T>(a, zero())).is_err());
        let c = std::panic::AssertUnwindSafe(&cellule);
        assert!(catch_unwind(|| c.read_le::<T>(a)).is_err());
        assert!(catch_unwind(|| c.write_le::<T>(a, zero())).is_err());
    }
}

#[test]
fn memoire_toutes_largeurs_et_adresses() {
    let m: Vec<u8> = (0..64_u8).map(|i| i.wrapping_mul(37) ^ 0xA5).collect();
    macro_rules! essaie {
        ($($t:ty),*) => {
            $(verifie_largeur::<$t>(&m, |d| <$t>::from_le_bytes(d.try_into().unwrap()), |d| <$t>::from_be_bytes(d.try_into().unwrap()));)*
        };
    }
    essaie!(u8, u16, u32, u64, usize, i8, i16, i32, i64);
    assert!([0_u8; 0].is_empty() && catch_unwind(|| [0_u8; 0].read_le::<u32>(0)).is_err());
}

#[test]
fn tampons_alignes_et_nuls() {
    assert_eq!(align_of::<Bytes<3>>(), 8);
    for _ in 0..100 {
        let c = OwnedBytesCellPtr::<0x8006>::new_zeroed();
        assert_eq!(c.as_ptr() as usize % 8, 0);
        assert_eq!(c.len(), 0x8006);
        assert!(unsafe { c.as_arr() }.iter().all(|b| *b == 0));
    }
    let mut boite = zeroed_box::<Bytes<256>>();
    boite.fill(7);
    make_zero(&mut boite[16..32]);
    assert_eq!(boite.iter().filter(|b| **b == 0).count(), 16);
    let depuis: OwnedBytesCellPtr<256> = boite.into();
    assert_eq!((depuis.read(15), depuis.read(16), depuis.read(32)), (7, 0, 7));
    let mut b = BoxedByteSlice::new_zeroed(10);
    b.write_le(2, 0x1234_u16);
    assert_eq!((&b[..4], b.len()), (&[0, 0, 0x34, 0x12][..], 10));
}

#[derive(Savestate, Clone, Debug, PartialEq, Default)]
struct Simplet {
    a: u16,
    b: Option<i32>,
    c: (bool, u8),
    #[load(value = "9")]
    #[store(skip)]
    d: u8,
}

#[derive(Savestate, Clone, Debug, PartialEq)]
#[load(in_place_only)]
enum Appareil {
    Flash(Simplet),
    Vide,
}

#[derive(Savestate)]
#[load(in_place_only, post = "self.apres()")]
#[store(pre = "self.avant()", post = "self.fin(save)?")]
struct Machine<T: Copy> {
    v: [T; 3],
    appareil: Appareil,
    lanes: i32x4,
    cellule: Cell<u32>,
    octets: Box<Bytes<5>>,
    memoire: OwnedBytesCellPtr<16>,
    n: u8,
    #[load(with_in_place = "load_slice_in_place(&mut liste[..*n as usize], save)?")]
    #[store(with = "store_slice(&mut liste[..*n as usize], save)?")]
    liste: Box<[u16; 8]>,
    #[savestate(skip)]
    intouche: u32,
    #[savestate(skip)]
    avant: u32,
}

impl<T: Copy> Machine<T> {
    fn apres(&mut self) {
        self.intouche += 1;
    }
    fn avant(&mut self) {
        self.avant += 1;
        self.cellule.set(self.avant);
    }
    fn fin<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        save.start_field(b"fin")
    }
}

fn machine(k: u8) -> Machine<u32> {
    let memoire = OwnedBytesCellPtr::new_zeroed();
    memoire.write(3, k);
    let k32 = u32::from(k);
    Machine {
        v: [k32, k32 * 3, u32::MAX - k32],
        appareil: Appareil::Flash(Simplet { a: 513, b: Some(-i32::from(k)), c: (true, k), d: k }),
        lanes: i32x4::from_array([1, -2, i32::from(k), i32::MIN]),
        cellule: Cell::new(0),
        octets: Box::new(Bytes::new([k; 5])),
        memoire,
        n: 3,
        liste: Box::new([u16::from(k); 8]),
        intouche: 0,
        avant: 0,
    }
}

#[test]
fn etat_derive_aller_retour() {
    let mut source = machine(5);
    let etat = ecrit(&mut source);
    let mut cible = machine(77);
    lit(&etat, &mut cible).unwrap();
    assert_eq!(cible.v, source.v);
    assert_eq!(cible.appareil, Appareil::Flash(Simplet { a: 513, b: Some(-5), c: (true, 5), d: 9 }));
    assert_eq!(cible.lanes, source.lanes);
    assert_eq!((cible.cellule.get(), source.avant), (1, 1));
    assert_eq!((cible.octets[4], cible.memoire.read(3)), (5, 5));
    assert_eq!(*cible.liste, [5, 5, 5, 77, 77, 77, 77, 77]);
    assert_eq!((cible.intouche, cible.avant), (1, 0));
}

#[test]
fn etat_tronque_ou_altere_refuse_sans_panique() {
    let etat = ecrit(&mut machine(5));
    let utile = etat.len() - 4;
    assert!(PersistentReadSavestate::new(&etat[..7]).is_err());
    assert!(PersistentReadSavestate::new(b"autre format").is_err());
    for n in 8..utile {
        assert_eq!(lit(&etat[..n], &mut machine(1)), Err(ReadError::UnexpectedEnd), "{n}");
    }
    let mut champ = etat.clone();
    champ[8] ^= 1;
    assert_eq!(lit(&champ, &mut machine(1)), Err(ReadError::FieldMismatch));
    let mut autre_variante = machine(1);
    autre_variante.appareil = Appareil::Vide;
    assert_eq!(lit(&etat, &mut autre_variante), Err(ReadError::InvalidValue));
    let mut dix = etat[..8].to_vec();
    dix.push(10);
    assert_eq!(lit(&dix, &mut Simple::new(0)), Err(ReadError::InvalidValue));
    assert_eq!(lit(&dix, &mut Evenement::Rien), Err(ReadError::InvalidValue));
    assert_eq!(lit(&dix, &mut false), Err(ReadError::InvalidValue));
}
