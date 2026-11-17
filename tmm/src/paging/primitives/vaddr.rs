//! Virtual address type for the current architecture.
use crate::{
    arch,
    paging::{
        Address, PageTableIndex, accessor,
        primitives::{Primitive, impl_ops},
    },
};

use core::{fmt::Debug, ops};

/// Virtual address type for the current architecture.
#[derive(Clone, Copy, Hash)]
#[derive_const(PartialEq, Eq, PartialOrd, Ord)]
pub struct VirtAddr(u64);

impl Debug for VirtAddr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("VirtAddr")
            .field(&format_args!("{:x}", self.0))
            .finish()
    }
}

impl_ops!(blanket VirtAddr);

impl VirtAddr {
    /// The start of the higher half in virtual address space.
    pub const HIGHER_HALF_OFFSET: Self = arch::HIGHER_HALF_START;
    /// The max value for a virtual address on the current platform.
    pub const MAX: Self = VirtAddr::new_truncate(arch::VIRTUAL_ADDRESS_MAX);
    /// The min value for a virtual address on the current platform.
    pub const MIN: Self = VirtAddr::new(0);

    /// Returns true if the virtual address is null (0).
    pub const fn is_null(&self) -> bool {
        self.0 == 0
    }

    /// Dissolves a virtual address into its constituent page table indices for each level of the page table hierarchy.
    pub const fn dissolve(
        self,
    ) -> (
        PageTableIndex,
        PageTableIndex,
        PageTableIndex,
        PageTableIndex,
    ) {
        accessor::dissolve_address(self)
    }

    /// Returns the index in the l4 table this address corresponds to.
    pub const fn l4_index(&self) -> PageTableIndex {
        let (l4, _, _, _) = self.dissolve();
        l4
    }

    /// Returns the index in the l3 table this address corresponds to.
    pub const fn l3_index(&self) -> PageTableIndex {
        let (_, l3, _, _) = self.dissolve();
        l3
    }

    /// Returns the index in the l2 table this address corresponds to.
    pub const fn l2_index(&self) -> PageTableIndex {
        let (_, _, l2, _) = self.dissolve();
        l2
    }

    /// Returns the index in the l1 table this address corresponds to.
    pub const fn l1_index(&self) -> PageTableIndex {
        let (_, _, _, l1) = self.dissolve();
        l1
    }
}

impl Primitive for VirtAddr {}

const impl Address for VirtAddr {
    fn try_new(val: u64) -> Option<Self> {
        if arch::is_valid_virt(val) {
            Some(VirtAddr(val))
        } else {
            None
        }
    }

    unsafe fn new_unchecked(val: u64) -> Self {
        VirtAddr(val)
    }

    fn new_truncate(val: u64) -> Self {
        Self(arch::canonicalize_virt(val))
    }

    fn as_u64(&self) -> u64 {
        self.0
    }
}
