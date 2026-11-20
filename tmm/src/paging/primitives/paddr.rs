//! Physical address type for the current architecture.
use crate::{
    arch,
    paging::{
        Address, VirtAddr,
        primitives::{Primitive, impl_ops},
    },
};

use core::ops;

/// Physical address type for the current architecture.
#[derive(Clone, Copy, Hash)]
#[derive_const(PartialEq, Eq, PartialOrd, Ord)]
pub struct PhysAddr(u64);

impl core::fmt::Debug for PhysAddr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("PhysAddr")
            .field(&format_args!("{:x}", self.0))
            .finish()
    }
}

impl_ops!(blanket PhysAddr);

impl Primitive for PhysAddr {}

const impl Address for PhysAddr {
    fn try_new(val: u64) -> Option<Self> {
        if arch::is_valid_phys(val) {
            Some(PhysAddr(val))
        } else {
            None
        }
    }

    unsafe fn new_unchecked(val: u64) -> Self {
        PhysAddr(val)
    }

    fn new_truncate(val: u64) -> Self {
        Self(arch::canonicalize_phys(val))
    }

    fn as_u64(&self) -> u64 {
        self.0
    }
}

impl PhysAddr {
    /// Applies the given HHDM offset to the frame's starting address, returning the resulting virtual address.
    pub const fn translate_offset(&self, offset: VirtAddr) -> Option<VirtAddr> {
        let addr = match self.as_u64().checked_add(offset.as_u64()) {
            Some(addr) => addr,
            None => return None,
        };
        VirtAddr::try_new(addr)
    }
}
