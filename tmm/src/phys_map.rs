use core::{mem, ops::Deref};

use arrayvec::ArrayVec;
use cake::limine;

use crate::paging::{Address, PhysAddr, primitives::PhysRange};

#[derive(PartialEq, Eq, Clone, Debug)]
pub struct PhysMemMap {
    pub mut(self) entries: ArrayVec<PhysMemEntry, 0x20>,
}

impl PhysMemMap {
    pub fn new(entries: ArrayVec<PhysMemEntry, 0x20>) -> Self {
        Self { entries }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct PhysMemEntry {
    pub mut(self) range: PhysRange,
    pub mut(self) ty: PhysMemType,
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
#[repr(u8)]
pub enum PhysMemType {
    Usable = 0,
    Reserved,
    AcpiReclaimable,
    AcpiNvs,
    BadMem,
    BootloaderReclaimable,
    ExecutableAndModules,
    Framebuffer,
}

impl PhysMemType {
    pub const fn usable(&self) -> bool {
        matches!(self, PhysMemType::Usable)
    }
}

impl From<limine::memory_map::EntryType> for PhysMemType {
    fn from(value: limine::memory_map::EntryType) -> Self {
        unsafe {
            // SAFETY: EntryType is repr(transparent) u64 and
            // PhysMemType is valid for all discriminants of EntryType
            let value: u64 = mem::transmute(value);
            mem::transmute(value as u8)
        }
    }
}

impl From<&[cake::limine::memory_map::Entry]> for PhysMemMap {
    fn from(value: &[cake::limine::memory_map::Entry]) -> Self {
        let mut av = ArrayVec::new();
        av.extend(value.iter().map(|v| {
            let pbase = PhysAddr::new(v.base);
            PhysMemEntry {
                range: PhysRange::new_len(pbase, v.length),
                ty: v.entry_type.into(),
            }
        }));

        PhysMemMap { entries: av }
    }
}

impl Deref for PhysMemMap {
    type Target = [PhysMemEntry];

    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}
