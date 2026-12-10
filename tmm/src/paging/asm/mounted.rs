use core::mem::ManuallyDrop;

use cake::{log::error, securand::SecuRng};

use crate::{
    ContextualizedError, MapFlags, MemError,
    err::Contextualize,
    mem_err,
    paging::{
        Address, FragmentManager, FragmentSize, Frame, MemoryFragment, MemoryRange, Page,
        PageTableEntry, Small, VirtAddr,
        accessor::{self, PagetableAccessor},
        asm::{self, ctx},
        map::{Flush, MemoryMapper, SizedMemoryMapper},
        recursive::RecursivePageTable,
    },
    region::MemoryRegion,
};

/// Represents an address space who's page structure is currently mapped into one of the auxiliary recursive slots of the current address space.
///
/// This allows for direct access to the page tables of the mounted address space, enabling operations such as
/// mapping and unmapping pages within that address space.
pub struct MountedAddressSpace {
    pub(crate) l4_table_frame: Frame<Small>,
    pub(crate) table: RecursivePageTable<'static>,
    region: MemoryRegion,
}

impl MountedAddressSpace {
    pub fn create() -> Result<Self, ContextualizedError> {
        let mut ctx = ctx::current().with_ctx("failed to acquire core context")?;
        let (region, pti) = ctx
            .rm
            .reserve_l4(&mut SecuRng, "tmm::mas")
            .ok_or(mem_err!(OutOfMemory).with_ctx("failed to reserve l4"))?;

        let l4_table_frame: Frame<Small> =
            crate::reserve_frame().with_ctx("failed to allocate table frame")?;

        drop(ctx);
        unsafe {
            super::init_table(l4_table_frame, pti, true)
                .with_ctx("failed to init recursive mapping")?
        };
        let mut ctx = ctx::current().with_ctx("failed to acquire core context")?;

        let entry = ctx.mapper.p4_mut().read_entry(pti);
        assert!(!entry.is_present());
        unsafe {
            ctx.mapper
                .p4_mut()
                .set_entry(pti, PageTableEntry::new(l4_table_frame, MapFlags::WRITABLE))
        };

        let mut this = Self {
            l4_table_frame,
            table: unsafe { RecursivePageTable::current(pti) },
            region,
        };

        drop(ctx);
        this.copy_mappings_from_base(crate::regions::memory_map::get_local_managed().range, None)
            .with_ctx("failed to copy managed range")?;

        Ok(this)
    }

    /// Copies `src_range` from the current address space into `dest_range` if present, otherwise it identity maps the source.
    pub fn copy_mappings_from_base(
        &mut self,
        src_range: MemoryRange<VirtAddr>,
        dest_range: Option<MemoryRange<VirtAddr>>,
    ) -> Result<(), MemError> {
        let ctx = ctx::current()?;

        accessor::copy_mappings(&ctx.mapper, &mut self.table, src_range, dest_range)
    }

    /// Loads the current mounted address space, calling `target` with the stack base set to `new_stack_base`.
    ///
    /// Keep in mind that the stack on effectively all platforms grows down, so the base is the end of the stack.
    pub unsafe fn load(
        self,
        new_stack_base: VirtAddr,
        target: extern "C" fn() -> !,
    ) -> Result<!, MemError> {
        let md_self = ManuallyDrop::new(self);
        let pml4 = md_self.l4_table_frame.start_address().as_u64();

        let mut ctx = ctx::current()?;
        ctx.mapper = unsafe { RecursivePageTable::current(md_self.table.recursive_index) };
        drop(ctx); // Since we jump to another function, the Drop implementation doesn't get called. Explicitly drop the RefMut.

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

unsafe fn cleanup_mapped_address_space(
    mas: &mut MountedAddressSpace,
) -> Result<(), crate::paging::MemError> {
    let mut ctx = ctx::current()?;
    let mut pmm = asm::pmm();
    unsafe {
        accessor::cleanup_l3(
            mas.table.recursive_index(),
            &mut ctx.mapper,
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
