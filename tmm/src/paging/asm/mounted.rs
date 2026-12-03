use core::mem::{self, ManuallyDrop};

use cake::log::error;

use crate::{
    MapFlags, MemError,
    paging::{
        Address, AddressExt, FragmentManager, FragmentSize, Frame, Large, MemoryFragment,
        MemoryRange, Page, PageTable, PageTableEntry, Small, VirtAddr,
        accessor::{self, PagetableAccessor},
        asm::{self, AddressSpace},
        map::{Flush, MemoryMapper, SizedMemoryMapper},
        recursive::RecursivePageTable,
    },
};

/// Represents an address space who's page structure is currently mapped into one of the auxiliary recursive slots of the current address space.
///
/// This allows for direct access to the page tables of the mounted address space, enabling operations such as
/// mapping and unmapping pages within that address space.
pub struct MountedAddressSpace {
    pub(crate) l4_table_frame: Frame<Small>,
    pub(crate) scratch_page: Page<Large>,
    pub(crate) is_bootstrap: bool,
    pub(crate) table: RecursivePageTable<'static>,
    pub(crate) requested_recursive_index: crate::paging::PageTableIndex,
    pub(crate) rem: crate::paging::RecursiveEntryManager,
}

impl MountedAddressSpace {
    pub fn create() -> Result<Self, MemError> {
        todo!()
    }

    /// Copies `src_range` from the current address space into `dest_range` if present, otherwise it identity maps the source.
    pub fn copy_mappings_from_base(
        &mut self,
        src_range: MemoryRange<VirtAddr>,
        dest_range: Option<MemoryRange<VirtAddr>>,
    ) -> Result<(), MemError> {
        let a_as = asm::active();
        let mapper_lock = a_as.mapper.lock_inner_mapper();

        accessor::copy_mappings(&*mapper_lock, &mut self.table, src_range, dest_range)
    }

    /// Loads the current mounted address space, calling `target` with the stack base set to `new_stack_base`.
    ///
    /// Keep in mind that the stack on effectively all platforms grows down, so the base is the end of the stack.
    pub unsafe fn load(
        self,
        new_stack_base: VirtAddr,
        target: extern "C" fn() -> !,
    ) -> Result<!, MemError> {
        let mut drop = ManuallyDrop::new(self);
        let ads = unsafe { load(&mut drop) }?;

        let pml4 = ads.l4_table_frame.start_address().as_u64();

        let _ = unsafe { asm::set_active(ads)? };

        unsafe {
            core::arch::asm! {
                "mov cr3, {pml4}",          // load cr3
                "mov rsp, {stack_base}",         // update stack
                "xor rbp, rbp",         // clear rbp to avoid issues with stack unwinding
                "push 0",               // push a dummy return address to align the stack
                "jmp {exitpoint}",      // jump to exitpoint
                exitpoint = in(reg) target,
                pml4 = in(reg) pml4, // cr3
                stack_base = in(reg) new_stack_base.as_u64(),         // new stack top
                options(noreturn)
            }
        }
    }
}

impl<S> SizedMemoryMapper<S> for MountedAddressSpace
where
    S: FragmentSize,
    RecursivePageTable<'static>: SizedMemoryMapper<S>,
{
    fn map_primitive<A>(
        &mut self,
        page: Page<S>,
        frame: Frame<S>,
        flags: MapFlags,
        parent_table_flags: Option<MapFlags>,
        allocator: &mut A,
    ) -> Result<Flush, MemError>
    where
        A: FragmentManager<Frame<Small>, Small>,
    {
        self.table
            .map_primitive(page, frame, flags, parent_table_flags, allocator)
    }

    unsafe fn unmap_primitive(
        &mut self,
        page: Page<S>,
    ) -> Result<crate::paging::map::Unmapped<S>, MemError> {
        unsafe { self.table.unmap_primitive(page) }
    }
}

impl MemoryMapper for MountedAddressSpace {}

impl PagetableAccessor for MountedAddressSpace {
    fn read_l4_table(&self) -> Result<crate::paging::VirtAddr, MemError> {
        self.table.read_l4_table()
    }

    fn read_l3_table(
        &self,
        l4_index: crate::paging::PageTableIndex,
    ) -> Result<crate::paging::VirtAddr, MemError> {
        self.table.read_l3_table(l4_index)
    }

    fn read_l2_table(
        &self,
        l4_index: crate::paging::PageTableIndex,
        l3_index: crate::paging::PageTableIndex,
    ) -> Result<crate::paging::VirtAddr, MemError> {
        self.table.read_l2_table(l4_index, l3_index)
    }

    fn read_l1_table(
        &self,
        l4_index: crate::paging::PageTableIndex,
        l3_index: crate::paging::PageTableIndex,
        l2_index: crate::paging::PageTableIndex,
    ) -> Result<crate::paging::VirtAddr, MemError> {
        self.table.read_l1_table(l4_index, l3_index, l2_index)
    }
}

pub(super) unsafe fn load(
    mounted: &mut MountedAddressSpace,
) -> Result<AddressSpace, crate::paging::MemError> {
    todo!()
}

unsafe fn cleanup_mapped_address_space(
    mas: &mut MountedAddressSpace,
) -> Result<(), crate::paging::MemError> {
    let a_as = asm::active();
    let mut mapper_lock = a_as.mapper.lock_inner_mapper();
    let mut pmm = asm::pmm();
    unsafe {
        accessor::cleanup_l3(
            mas.table.recursive_index(),
            &mut *mapper_lock,
            &mut *pmm,
            false,
        )?;
    }

    Ok(())
}

impl Drop for MountedAddressSpace {
    fn drop(&mut self) {
        if let Err(e) = unsafe { cleanup_mapped_address_space(self) } {
            error!("Failed to cleanup mapped address space: {:?}", e);
        }
    }
}
