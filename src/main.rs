/*
 * Little-endian ARMv5T emulator. No Jazelle, no DSP, no FCSE.
 */

use std::{env, fs, io, io::Write};

#[derive(Clone)]
enum ProcessorMode {
    User,
    System,
    Supervisor,
    Abort,
    Undefined,
    Interrupt,
    FastInterrupt,
}

enum Domain {
    NoAccess,
    Client,
    Manager,
}

impl Domain {
    fn deserialize(data: u32) -> Domain {
        match data {
            0b00 => Domain::NoAccess,
            0b01 => Domain::Client,
            0b11 => Domain::Manager,
            _ => panic!("Invalid domain!"),
        }
    }
}

#[derive(Clone)]
struct PSR {
    // A2.5
    n: bool,
    z: bool,
    c: bool,
    v: bool,
    // no Q because not implementing DSP instructions
    // no GE because ARMv6+
    j: bool,
    // no E because ARMv6+
    // no A because ARMv6+
    i: bool,
    f: bool,
    t: bool,
    m: ProcessorMode,
}

impl PSR {
    fn deserialize(data: u32) -> PSR {
        PSR {
            n: (data >> 31) != 0,
            z: ((data >> 31) & 0b1) != 0,
            c: ((data >> 30) & 0b1) != 0,
            v: ((data >> 29) & 0b1) != 0,
            j: ((data >> 24) & 0b1) != 0,
            i: ((data >> 7) & 0b1) != 0,
            f: ((data >> 6) & 0b1) != 0,
            t: ((data >> 5) & 0b1) != 0,
            m: match data & 0b11111 {
                0b10000 => ProcessorMode::User,
                0b10001 => ProcessorMode::FastInterrupt,
                0b10010 => ProcessorMode::Interrupt,
                0b10011 => ProcessorMode::Supervisor,
                0b10111 => ProcessorMode::Abort,
                0b11011 => ProcessorMode::Undefined,
                0b11111 => ProcessorMode::System,
                _ => panic!("Invalid processor mode bits in PSR"),
            },
        }
    }
}

struct PL011 {}

impl PL011 {
    fn write8(reg_idx: u32, val: u8) {
        assert_eq!(reg_idx & 0b11, 0);

        match reg_idx {
            0x000 => {
                let mut stdout = io::stdout().lock();
                let _ = stdout.write_all(&[val]);
            }
            _ => {}
        }
    }
}

struct PhysicalAddressSpace {
    memory: Box<[u8; 0x4000_0000]>, // starting from address 0
    pl011: PL011,                   // starting at address 0x4000_0000
}

impl PhysicalAddressSpace {
    fn read8(&self, pa: u32) -> u8 {
        assert!((pa as usize) < self.memory.len());
        self.memory[pa as usize]
    }

    fn read16(&self, pa: u32) -> u16 {
        assert_eq!(pa & 0b1, 0);
        (u16::from(self.read8(pa + 1)) << 8) | u16::from(self.read8(pa))
    }

    fn read32(&self, pa: u32) -> u32 {
        assert_eq!(pa & 0b11, 0);
        (u32::from(self.read16(pa + 2)) << 16) | u32::from(self.read16(pa))
    }
}

enum FirstLevelDescriptor {
    Fault,
    Coarse(FirstLevelDescriptorCoarse),
    Section(FirstLevelDescriptorSection),
    Fine(FirstLevelDescriptorFine),
}

impl FirstLevelDescriptor {
    fn deserialize(data: u32) -> FirstLevelDescriptor {
        match data & 0b11 {
            0b00 => FirstLevelDescriptor::Fault,
            0b01 => FirstLevelDescriptor::Coarse(FirstLevelDescriptorCoarse {
                base_address: data >> 10,
                domain: Domain::deserialize((data >> 5) & 0b1111),
            }),
            0b10 => FirstLevelDescriptor::Section(FirstLevelDescriptorSection {
                base_address: data >> 20,
                ap: AP::deserialize((data >> 10) & 0b11),
                domain: Domain::deserialize((data >> 5) & 0b1111),
                c: ((data >> 3) & 1) != 0,
                b: ((data >> 2) & 1) != 0,
            }),
            0b11 => FirstLevelDescriptor::Fine(FirstLevelDescriptorFine {
                base_address: data >> 12,
                domain: Domain::deserialize((data >> 5) & 0b1111),
            }),
            _ => unreachable!(),
        }
    }
}

struct FirstLevelDescriptorCoarse {
    base_address: u32,
    domain: Domain,
}

struct FirstLevelDescriptorSection {
    base_address: u32,
    ap: AP,
    domain: Domain,
    c: bool,
    b: bool,
}

struct FirstLevelDescriptorFine {
    base_address: u32,
    domain: Domain,
}

enum SecondLevelDescriptor {
    Fault,
    Large(SecondLevelDescriptorLarge),
    Small(SecondLevelDescriptorSmall),
    Tiny(SecondLevelDescriptorTiny),
}

impl SecondLevelDescriptor {
    fn deserialize(data: u32) -> SecondLevelDescriptor {
        match data & 0b11 {
            0b00 => SecondLevelDescriptor::Fault,
            0b01 => SecondLevelDescriptor::Large(SecondLevelDescriptorLarge {
                base_address: data >> 16,
                ap3: AP::deserialize((data >> 10) & 0b11),
                ap2: AP::deserialize((data >> 8) & 0b11),
                ap1: AP::deserialize((data >> 6) & 0b11),
                ap0: AP::deserialize((data >> 4) & 0b11),
                c: ((data >> 3) & 1) != 0,
                b: ((data >> 2) & 1) != 0,
            }),
            0b10 => SecondLevelDescriptor::Small(SecondLevelDescriptorSmall {
                base_address: data >> 12,
                ap3: AP::deserialize((data >> 10) & 0b11),
                ap2: AP::deserialize((data >> 8) & 0b11),
                ap1: AP::deserialize((data >> 6) & 0b11),
                ap0: AP::deserialize((data >> 4) & 0b11),
                c: ((data >> 3) & 1) != 0,
                b: ((data >> 2) & 1) != 0,
            }),
            0b11 => SecondLevelDescriptor::Tiny(SecondLevelDescriptorTiny {
                base_address: data >> 10,
                ap: AP::deserialize((data >> 4) & 0b11),
                c: ((data >> 3) & 1) != 0,
                b: ((data >> 2) & 1) != 0,
            }),
            _ => unreachable!(),
        }
    }
}

struct SecondLevelDescriptorLarge {
    base_address: u32,
    ap3: AP,
    ap2: AP,
    ap1: AP,
    ap0: AP,
    c: bool,
    b: bool,
}

struct SecondLevelDescriptorSmall {
    base_address: u32,
    ap3: AP,
    ap2: AP,
    ap1: AP,
    ap0: AP,
    c: bool,
    b: bool,
}

struct SecondLevelDescriptorTiny {
    base_address: u32,
    ap: AP,
    c: bool,
    b: bool,
}

enum AP {
    NoAccess,
    PrivilegedAccess,
    UserReadOnly, // That is, read-only in user-mode, and RW in kernel...
    FullAccess,
}

impl AP {
    fn deserialize(data: u32) -> AP {
        match data {
            0b00 => AP::NoAccess,
            0b01 => AP::PrivilegedAccess,
            0b10 => AP::UserReadOnly,
            0b11 => AP::FullAccess,
            _ => unreachable!(),
        }
    }
}

enum Instruction {
    Branch(BranchInstruction),
    DataProcessing(DataProcessingInstruction),
    Multiply(MultiplyInstruction),
    // No parallel add + sub instructions, because ARMv6+
    // No extend instructions, because ARMv6+
    MiscArithmetic(MiscArithmeticInstruction),
    OtherMisc(OtherMiscInstruction),
    StatusRegisterAccess(StatusRegisterAccessInstruction),
    LoadStore(LoadStoreInstruction),
    LoadStoreMultiple(LoadStoreMultipleInstruction),
    Semaphore(SemaphoreInstruction),
    ExceptionGenerating(ExceptionGeneratingInstruction),
    Coprocessor(CoprocessorInstruction),

}



struct ARMvEGG {
    gp_regs: [u32; 16],
    svc_regs: [u32; 2],
    abt_regs: [u32; 2],
    und_regs: [u32; 2],
    irq_regs: [u32; 2],
    fiq_regs: [u32; 2],
    ttbr: u32,
    address_space: PhysicalAddressSpace,
    cpsr: PSR,
    spsr_svc: PSR,
    spsr_abt: PSR,
    spsr_und: PSR,
    spsr_irq: PSR,
    spsr_fiq: PSR,
}

impl ARMvEGG {
    fn get_ttbr(&self) -> u32 {
        assert_eq!(self.ttbr & !0xffff_c000, 0);
        self.ttbr
    }

    fn resolve_va(&mut self, va: u32) -> u32 {
        // ARM manual 2005
        // B4-30
        match FirstLevelDescriptor::deserialize(
            self.address_space
                .read32(self.get_ttbr() | ((va >> 18) & !0b11)),
        ) {
            FirstLevelDescriptor::Fault => todo!("fault"),
            FirstLevelDescriptor::Coarse(desc) => {
                match SecondLevelDescriptor::deserialize(
                    self.address_space
                        .read32((desc.base_address << 10) | ((va >> 10) & 0b1111111100)),
                ) {
                    SecondLevelDescriptor::Fault => todo!(),
                    SecondLevelDescriptor::Large(desc) => todo!(),
                    SecondLevelDescriptor::Small(desc) => todo!(),
                    SecondLevelDescriptor::Tiny(desc) => todo!(),
                }
            }
            FirstLevelDescriptor::Section(desc) => todo!(),
            FirstLevelDescriptor::Fine(desc) => todo!(),
        }
    }

    fn read32(&self, addr: u32) -> u32 {
        self.address_space.read32(addr)
    }

    fn get_reg(&self, idx: usize) -> u32 {
        assert!(idx < 16);
        self.gp_regs[idx]
    }

    fn set_reg(&mut self, idx: usize, val: u32) {
        assert!(idx < 16);
        self.gp_regs[idx] = val;
    }

    fn get_pc(&self) -> u32 {
        self.get_reg(15)
    }

    fn pc_add4(&mut self) {
        self.gp_regs[15] += 4;
    }

    fn step(&mut self) {
        // TODO: check CP15 to see if virtual memory is enabled.
        let insn = self.read32(self.get_pc());
        todo!("{}", format!("Instruction 0x{insn:x} is unsupported"));
    }

    fn get_spsr(&self) -> Option<PSR> {
        match self.cpsr.m {
            ProcessorMode::User => None,
            ProcessorMode::System => None,
            ProcessorMode::Supervisor => Some(self.spsr_svc.clone()),
            ProcessorMode::Abort => Some(self.spsr_abt.clone()),
            ProcessorMode::Undefined => Some(self.spsr_und.clone()),
            ProcessorMode::Interrupt => Some(self.spsr_irq.clone()),
            ProcessorMode::FastInterrupt => Some(self.spsr_fiq.clone()),
        }
    }
}

fn main() {
    let mut args = env::args();

    let program = fs::read(args.nth(1).expect("EGG REQUIRED.")).expect("FAILED TO INGEST EGG.");

    let mut cpu = ARMvEGG {
        gp_regs: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 /* sp */, 0 /* lr */, 0x8000 /* pc */],
        svc_regs: [0; 2],
        abt_regs: [0; 2],
        und_regs: [0; 2],
        irq_regs: [0; 2],
        fiq_regs: [0; 2],
        ttbr: 0,
        address_space: PhysicalAddressSpace {
            memory: vec![0u8; 0x4000_0000].try_into().unwrap(),
            pl011: PL011 {},
        },
        cpsr: PSR {
            n: false,
            z: false,
            c: false,
            v: false,
            j: false,
            i: false,
            f: false,
            t: false,
            m: ProcessorMode::Supervisor,
        },
        spsr_abt: PSR {
            n: false,
            z: false,
            c: false,
            v: false,
            j: false,
            i: false,
            f: false,
            t: false,
            m: ProcessorMode::Undefined,
        },
        spsr_svc: PSR {
            n: false,
            z: false,
            c: false,
            v: false,
            j: false,
            i: false,
            f: false,
            t: false,
            m: ProcessorMode::Undefined,
        },
        spsr_fiq: PSR {
            n: false,
            z: false,
            c: false,
            v: false,
            j: false,
            i: false,
            f: false,
            t: false,
            m: ProcessorMode::Undefined,
        },
        spsr_irq: PSR {
            n: false,
            z: false,
            c: false,
            v: false,
            j: false,
            i: false,
            f: false,
            t: false,
            m: ProcessorMode::Undefined,
        },
        spsr_und: PSR {
            n: false,
            z: false,
            c: false,
            v: false,
            j: false,
            i: false,
            f: false,
            t: false,
            m: ProcessorMode::Undefined,
        },
    };

    cpu.address_space.memory[0x8000..(0x8000 + program.len())].copy_from_slice(&program);

    loop {
        cpu.step();
    }
}
