//! Address Space Management (ASM) module for nmm.

use core::{
    cell::{Ref, RefCell},
    mem::{self, transmute},
};

use cake::{OnceMutex, OnceMutexGuard, log::trace};

use crate::{
    MapFlags, MemError,
    arch::{self},
    bitmap::{PhysicalMemoryManager, VirtualMemoryManager},
    corelocal::{CoreLocal, NoDefaultInit},
    mem_err,
    paging::{
        Address, AddressExt, FragmentSize, Frame, Large, MemoryFragment, Page, PageTable,
        PageTableEntry, PageTableIndex, Small,
        accessor::{self},
        heapless::HeaplessAllocator,
        map::{LocalMemoryMapper, MapperMut, SizedMemoryMapper},
        recursive::RecursivePageTable,
    },
    region::RegionManager,
};

pub(crate) mod ctx;
mod mounted;

pub use mounted::MountedAddressSpace;

static PHYSICAL_MEMORY_MANAGER: OnceMutex<PhysicalMemoryManager> = OnceMutex::uninitialized();

pub(crate) fn pmm() -> OnceMutexGuard<'static, PhysicalMemoryManager> {
    PHYSICAL_MEMORY_MANAGER.get()
}

/// Sets the global physical memory manager. This function should only be called once during system initialization.
/// Returns true if the physical memory manager was successfully set, false if it was already set.
pub(crate) fn set_pmm(pmm: PhysicalMemoryManager) -> bool {
    let mut pmm = Some(pmm);
    PHYSICAL_MEMORY_MANAGER.call_init(|| pmm.take().unwrap());
    pmm.is_none()
}

/// Zeros out the given frame by mapping it to a known V.A. and writing zeros to it.
///
/// This requires access to the scratch page, so this cannot be called from within a [with_scratch_frame] call.
///
/// # Safety
///
/// The caller must ensure that the given frame obeys the following constraints:
/// - The frame must be in a valid memory region, e.g. not RESERVED or BAD_MEMORY.
/// - The frame must not be mapped to to memory that is currently in use, e.g. by the kernel or a module.
pub(crate) unsafe fn zero_frame<S>(frame: Frame<S>) -> Result<(), MemError>
where
    S: FragmentSize,
    RecursivePageTable<'static>: SizedMemoryMapper<S>,
{
    unsafe {
        map_with_scratch_page(frame, MapFlags::WRITABLE, |page| {
            let ptr = page.start_address().as_mut_ptr::<u8>();
            core::ptr::write_bytes(ptr, 0, S::SIZE as usize);
        })
    }
}

/// Executes the given closure with a scratch page mapped to the given frame.
/// The scratch page is a known virtual address that can be used to temporarily map physical memory.
///
/// **The given page WILL NOT be valid after the closure returns.**
pub(crate) unsafe fn map_with_scratch_page<S, F, R>(
    src: Frame<S>,
    flags: MapFlags,
    f: F,
) -> Result<R, MemError>
where
    S: FragmentSize,
    F: FnOnce(Page<S>) -> R,
    RecursivePageTable<'static>: SizedMemoryMapper<S>,
{
    let dst = {
        let mut ctx = ctx::current()?;
        let dst = unsafe { transmute::<Page<Large>, Page<S>>(ctx.scratch_page) };
        let mut pmm = pmm();

        ctx.mapper
            .map_primitive(dst, src, flags, None, &mut *pmm)?
            .flush();
        dst
    };

    let res = f(dst);

    let mut ctx = ctx::current()?;
    unsafe {
        ctx.mapper
            .unmap_primitive(dst)
            .expect("failed to unmap just mapped region")
            .flush()
    };

    Ok(res)
}

pub(crate) unsafe fn init_table(
    l4: Frame<Small>,
    recursive_idx: PageTableIndex,
    zero: bool,
) -> Result<(), MemError> {
    unsafe {
        map_with_scratch_page(l4, MapFlags::WRITABLE, |page| {
            let pml4 = &mut *page.start_address().as_mut_ptr::<PageTable>();

            if zero {
                pml4.zero();
            }

            pml4.set_entry(recursive_idx, PageTableEntry::new(l4, MapFlags::WRITABLE));
        })
    }
}

pub(crate) unsafe fn init_recursive_mapping(
    child: Frame<Small>,
    recursive_idx: PageTableIndex,
    should_zero_child: bool,
) -> Result<(), MemError> {
    trace!(
        "Initializing recursive mapping for child frame {:#x} at index {:?}",
        child.start_address().as_u64(),
        recursive_idx
    );
    unsafe {
        init_table(child, recursive_idx, should_zero_child)?;
        let mut ctx = ctx::current()?;
        let p4 = ctx.mapper.p4_mut();
        let entry = p4.read_entry(recursive_idx);
        if entry.is_present() {
            return mem_err!(Err MalformedPageStructure::AlreadyMapped(entry.addr()));
        }

        p4.set_entry(
            recursive_idx,
            PageTableEntry::new(child, MapFlags::WRITABLE),
        );

        Ok(())
    }
}
